//! Ziele für den Tag: was Takt vorschlägt, was man sich selbst vornimmt und wann ein Ziel erreicht ist.
//! Dazu, was die Ziele brauchen: die Reihenfolge der Tickets und die Arbeitszeit eines Tages.

use chrono::NaiveDate;
use takt_core::goals::{MAX_GOALS, carried, is_reached, propose, rest_of, score, sort_tickets};
use takt_core::time::add_days;
use takt_core::types::*;
use takt_core::workday::{capacity, fixed_slots};

const THURSDAY: u32 = 10;
/// Ein Arbeitstag ohne Pause
const DAY: Minute = 480;

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn today() -> NaiveDate {
    date(THURSDAY)
}

fn ticket(id: &str, estimate: Minute) -> Ticket {
    Ticket { id: id.into(), title: id.into(), column: Some("Offen".into()), estimate: Some(estimate), ..Ticket::default() }
}

fn with_priority(priority: &str, ticket: Ticket) -> Ticket {
    Ticket { priority: Some(priority.into()), ..ticket }
}

fn setup_with(mut tickets: Vec<Ticket>, settings: Settings) -> PlanState {
    for (index, ticket) in tickets.iter_mut().enumerate() {
        ticket.board_index = index;
    }
    PlanState::new(tickets, settings, Adjust::default())
}

fn setup(tickets: Vec<Ticket>) -> PlanState {
    setup_with(tickets, Settings::default())
}

/// Die Uhr steht, gestoppt ist das Genannte: `[("A", 30)]`.
fn stopped<const N: usize>(tracked: [(&str, Minute); N]) -> Clock {
    Clock { tracked: tracked.into_iter().map(|(id, minutes)| (id.to_string(), minutes)).collect(), ..Clock::default() }
}

/// Ein Vorschlag von Takt, der Tag läuft noch
fn goal(id: &str) -> Goal {
    Goal { id: id.into(), title: id.into(), reached: None, own: false }
}

/// Ein Ziel, das man sich selbst vorgenommen hat
fn own(id: &str) -> Goal {
    Goal { own: true, ..goal(id) }
}

fn ids(goals: &[Goal]) -> Vec<&str> {
    goals.iter().map(|goal| goal.id.as_str()).collect()
}

/// Was Takt für heute vorschlägt, ohne dass je eine Uhr lief und ohne eigene Ziele
fn suggest(state: &PlanState, budget: Minute) -> Vec<String> {
    propose(state, &Clock::default(), today(), budget, &[]).into_iter().map(|goal| goal.id).collect()
}

mod umfang {
    use super::*;

    fn rest(ticket: &Ticket, clock: &Clock) -> Minute {
        rest_of(ticket, &Settings::default(), clock)
    }

    #[test]
    fn zieht_von_der_schaetzung_ab_was_in_youtrack_gebucht_ist() {
        let booked = |estimate, spent| rest(&Ticket { spent: Some(spent), ..ticket("A", estimate) }, &Clock::default());
        assert_eq!(rest(&ticket("A", 240), &Clock::default()), 240);
        assert_eq!(booked(240, 180), 60);
        // Aufgebraucht oder überzogen: Solange das Ticket offen ist, bleibt eine halbe Stunde.
        assert_eq!((booked(60, 60), booked(60, 90), booked(0, 0)), (30, 30, 30));
    }

    #[test]
    fn nimmt_ohne_schaetzung_die_annahme_aus_den_einstellungen() {
        let open = Ticket { estimate: None, spent: Some(300), ..ticket("A", 0) };
        // Ohne Schätzung sagt die Buchung in YouTrack nichts. Es zählt nur, was in Takt gestoppt ist.
        assert_eq!(rest(&open, &Clock::default()), 60);
        assert_eq!(rest(&open, &stopped([("A", 40)])), 20);
        assert_eq!(rest(&open, &stopped([("A", 75)])), 30);

        let assumed = |default_estimate| rest_of(&open, &Settings { default_estimate, ..Settings::default() }, &Clock::default());
        assert_eq!((assumed(240), assumed(5)), (240, 15));
    }

    #[test]
    fn zaehlt_gestoppte_und_gebuchte_zeit_nicht_doppelt() {
        let booked = |spent| Ticket { spent: Some(spent), ..ticket("A", 120) };
        // 60 Minuten gestoppt und dieselben 60 in YouTrack gebucht: Es bleiben 60.
        assert_eq!(rest(&booked(60), &stopped([("A", 60)])), 60);
        // Es gilt, was mehr ist.
        assert_eq!(rest(&booked(90), &stopped([("A", 60)])), 30);
        assert_eq!(rest(&booked(30), &stopped([("A", 60)])), 60);
        // Zeit an anderen Tickets geht nicht ab.
        assert_eq!(rest(&booked(0), &stopped([("B", 60)])), 120);
    }

    #[test]
    fn rundet_auf_fuenf_minuten_auf_und_bleibt_bei_einer_viertelstunde() {
        let left = |tracked| rest(&ticket("A", 100), &stopped([("A", tracked)]));
        assert_eq!([33, 35, 58, 84, 86, 99].map(left), [70, 65, 45, 20, 15, 15]);
    }
}

mod punkte {
    use super::*;

    fn points(ticket: &Ticket) -> u32 {
        score(ticket, &Settings::default(), today())
    }

    /// Ein normales Ticket, vor so vielen Tagen angelegt. Für sich hat es 40 Punkte.
    fn aged(days: i64) -> Ticket {
        Ticket { created: Some(add_days(today(), -days)), ..ticket("A", 60) }
    }

    #[test]
    fn zaehlt_zwanzig_punkte_je_stufe_der_prioritaet() {
        let of = |priority| points(&with_priority(priority, ticket("A", 60)));
        assert_eq!(["Show-stopper", "Critical", "Major", "Normal", "Minor", "Trivial"].map(of), [100, 80, 60, 40, 20, 0]);
        // Unbekannte Namen und Tickets ohne Priorität gelten als normal.
        assert_eq!((of("Irgendwann"), points(&ticket("A", 60))), (40, 40));
    }

    #[test]
    fn zaehlt_einen_punkt_je_zwei_tage_alter_und_hoechstens_dreissig() {
        let age = |days| points(&aged(days)) - 40;
        assert_eq!([0, 1, 2, 10, 59, 60, 400].map(age), [0, 0, 1, 5, 29, 30, 30]);
        // Ohne Datum gibt es kein Alter, und eines in der Zukunft zählt nicht.
        assert_eq!((points(&ticket("A", 60)), age(-3)), (40, 0));
    }

    #[test]
    fn laesst_ein_altes_minor_nie_vor_ein_critical() {
        assert_eq!((points(&with_priority("Minor", aged(400))), points(&with_priority("Critical", aged(0)))), (50, 80));
    }

    #[test]
    fn zieht_vor_was_ueberfaellig_oder_bald_faellig_ist() {
        let due = |day| points(&Ticket { due: Some(date(day)), ..ticket("A", 60) }) - 40;
        // Gestern, heute und bis übermorgen. Ab Sonntag, dem 13., ist noch Zeit.
        assert_eq!([1, 9, 10, 11, 12, 13, 31].map(due), [100, 100, 100, 100, 100, 0, 0]);
    }

    #[test]
    fn zieht_spalten_vor_die_zuerst_drankommen() {
        let working = Ticket { column: Some("In Arbeit".into()), ..ticket("A", 60) };
        assert_eq!(points(&working), 60);
        // Was in den Einstellungen steht, geht vor dem Namen der Spalte.
        let roles = [("In Arbeit".to_string(), ColumnRole::Normal), ("Offen".to_string(), ColumnRole::First)];
        let settings = Settings { column_roles: roles.into(), ..Settings::default() };
        assert_eq!((score(&working, &settings, today()), score(&ticket("A", 60), &settings, today())), (40, 60));
    }

    #[test]
    fn zaehlt_alles_zusammen() {
        // Wie WEB-412 im Beispiel, dazu überfällig: 80 für „Critical“, 1 für drei Tage, 100 fürs Datum, 20 für die Spalte.
        let urgent = Ticket { column: Some("In Arbeit".into()), due: Some(date(9)), ..with_priority("Critical", aged(3)) };
        assert_eq!(points(&urgent), 201);
        // Die Punkte hängen am Tag: Morgen ist dasselbe Ticket einen Tag älter.
        assert_eq!(score(&urgent, &Settings::default(), date(11)), 202);
    }
}

mod vorschlag {
    use super::*;

    #[test]
    fn ordnet_nach_punkten_dann_nach_umfang_dann_wie_auf_dem_board() {
        let tickets = vec![
            ticket("A", 60),
            with_priority("Minor", ticket("B", 30)),
            ticket("C", 30),
            with_priority("Critical", ticket("D", 60)),
            Ticket { created: Some(date(1)), ..ticket("E", 120) },
            ticket("F", 60),
        ];
        // D ist am dringendsten, E am ältesten. C, A und F haben gleich viele Punkte: das kleinere zuerst, dann das obere.
        assert_eq!(suggest(&setup(tickets), DAY), ["D", "E", "C", "A", "F"]);
    }

    #[test]
    fn ueberspringt_was_nicht_mehr_in_den_tag_passt() {
        let state = setup(vec![ticket("A", 300), ticket("B", 300), with_priority("Minor", ticket("C", 60))]);
        assert_eq!(suggest(&state, DAY), ["A", "C"]);
        // Ist der Tag genau voll, kommt nichts mehr dazu.
        assert_eq!(suggest(&setup(vec![ticket("A", 240), ticket("B", 240), ticket("C", 240)]), DAY), ["A", "B"]);
    }

    #[test]
    fn nimmt_das_erste_ticket_immer_auch_wenn_es_groesser_ist_als_der_tag() {
        let state = setup(vec![with_priority("Critical", ticket("A", 720)), ticket("B", 60)]);
        assert_eq!(suggest(&state, DAY), ["A"]);
        assert_eq!(suggest(&state, 15), ["A"]);
        // Steht schon ein Ziel fest, gilt das nicht mehr, auch wenn dessen Ticket verschwunden ist.
        let kept = propose(&state, &Clock::default(), today(), 30, &[own("X-1")]);
        assert_eq!(ids(&kept), ["X-1"]);
    }

    #[test]
    fn schlaegt_ohne_zeit_nichts_vor() {
        let state = setup(vec![ticket("A", 60)]);
        assert!(suggest(&state, 0).is_empty() && suggest(&state, -45).is_empty());
        // Was bleiben soll, bleibt trotzdem.
        assert_eq!(propose(&state, &Clock::default(), today(), 0, &[own("A")]), [own("A")]);
    }

    #[test]
    fn schlaegt_hoechstens_fuenf_ziele_vor() {
        let state = setup(["A", "B", "C", "D", "E", "F", "G"].map(|id| ticket(id, 15)).into());
        assert_eq!(MAX_GOALS, 5);
        assert_eq!(suggest(&state, DAY), ["A", "B", "C", "D", "E"]);
        // Eigene Ziele zählen mit.
        let two = [own("F"), own("G")];
        assert_eq!(ids(&propose(&state, &Clock::default(), today(), DAY, &two)), ["F", "G", "A", "B", "C"]);
        // Wer sich mehr vornimmt, behält alles. Takt legt dann nichts dazu.
        let six = ["A", "B", "C", "D", "E", "F"].map(own);
        assert_eq!(propose(&state, &Clock::default(), today(), DAY, &six), six);
    }

    #[test]
    fn stellt_voran_was_bleiben_soll_und_rechnet_dessen_zeit_ab() {
        let state = setup(vec![ticket("A", 300), ticket("B", 60), Ticket { title: "Neuer Titel".into(), ..ticket("C", 300) }]);
        let keep = [Goal { id: "C".into(), title: "Alter Titel".into(), reached: None, own: true }];
        let goals = propose(&state, &Clock::default(), today(), DAY, &keep);
        // C bleibt, wie es war, und braucht 300 der 480 Minuten. A passt nicht mehr dazu, B schon.
        assert_eq!(goals, [keep[0].clone(), goal("B")]);
    }

    #[test]
    fn rechnet_fuer_erledigtes_und_verschwundenes_keine_zeit_ab() {
        let mut state = setup(vec![ticket("A", 300), Ticket { resolved: true, ..ticket("B", 300) }, ticket("C", 300), ticket("D", 300)]);
        state.complete("C", today());
        let keep = [own("B"), own("C"), own("X-1")];
        assert_eq!(ids(&propose(&state, &Clock::default(), today(), DAY, &keep)), ["B", "C", "X-1", "A"]);
    }

    #[test]
    fn schlaegt_nichts_vor_was_geschlossen_oder_abgehakt_ist() {
        let tickets = vec![
            Ticket { column: Some("Fertig".into()), ..ticket("A", 60) },
            Ticket { resolved: true, ..ticket("B", 60) },
            ticket("C", 60),
            ticket("D", 60),
        ];
        let mut state = setup(tickets);
        state.complete("C", today());
        assert_eq!(suggest(&state, DAY), ["D"]);
        state.reopen("C");
        assert_eq!(suggest(&state, DAY), ["C", "D"]);
    }

    #[test]
    fn kommt_ohne_arbeitstage_zurecht() {
        let state = setup_with(vec![ticket("A", 60)], Settings { work_days: Vec::new(), ..Settings::default() });
        let budget = capacity(today(), &state.settings);
        assert_eq!(budget, 0);
        assert!(suggest(&state, budget).is_empty());
    }

    #[test]
    fn kuemmert_sich_nicht_um_gestoppte_zeit_an_tickets_die_kein_ziel_werden() {
        let mut state = setup(vec![ticket("A", 120), ticket("B", 60), ticket("C", 60)]);
        state.complete("B", today());
        // An B und an einem Ticket, das nicht auf dem Board steht, wurde gestoppt. Vorgeschlagen wird dasselbe wie ohne.
        let clock = Clock { latest: Some("B".into()), ..stopped([("B", 45), ("X-1", 300)]) };
        assert_eq!(ids(&propose(&state, &clock, today(), DAY, &[])), ["C", "A"]);
        assert_eq!(suggest(&state, DAY), ["C", "A"]);
    }

    #[test]
    fn zieht_gestoppte_zeit_vom_umfang_ab() {
        let state = setup(vec![with_priority("Critical", ticket("A", 300)), ticket("B", 300)]);
        assert_eq!(suggest(&state, DAY), ["A"]);
        // Nach zweieinhalb Stunden an A ist auch für B Platz.
        assert_eq!(ids(&propose(&state, &stopped([("A", 150)]), today(), DAY, &[])), ["A", "B"]);
    }

    #[test]
    fn schlaegt_bei_gleichem_stand_dasselbe_vor() {
        let tickets = vec![
            ticket("A", 90),
            with_priority("Major", ticket("B", 45)),
            ticket("C", 90),
            Ticket { created: Some(date(1)), ..ticket("D", 200) },
        ];
        let state = setup(tickets);
        let clock = stopped([("A", 20), ("C", 20)]);
        let first = propose(&state, &clock, today(), DAY, &[own("C")]);
        assert_eq!(ids(&first), ["C", "B", "D", "A"]);
        assert_eq!(propose(&state, &clock, today(), DAY, &[own("C")]), first);
    }

    #[test]
    fn schlaegt_fuer_den_beispieltag_vor_was_draengt_und_noch_passt() {
        use chrono::{Local, TimeZone};
        use takt_core::demo;
        use takt_core::time::moment_of;
        use takt_core::view::tracked;

        let now = Local.with_ymd_and_hms(2026, 12, 10, 10, 7, 30).unwrap();
        let state = PlanState::new(demo::tickets(today()), Settings::default(), Adjust::default());
        let log = demo::log(now, &state.settings);
        // Was vom Tag noch zu füllen ist: die Arbeitszeit ohne das, was heute schon gestoppt wurde.
        let budget = capacity(today(), &state.settings) - tracked(&log.blocks(&[today()], moment_of(now)));
        assert_eq!(budget, 353);
        let goals = propose(&state, &log.clock(now), today(), budget, &[]);
        // Zwei fällige Tickets, das kritische in Arbeit, das älteste. Für die nächsten ist der Tag zu kurz, WEB-420 passt noch.
        assert_eq!(ids(&goals), ["WEB-398", "WEB-431", "WEB-412", "OPS-33", "WEB-420"]);
        assert_eq!(goals[0].title, "CSV-Export bricht bei Umlauten ab");
    }
}

mod reihenfolge {
    use super::*;

    fn order(state: &PlanState, clock: &Clock) -> Vec<String> {
        sort_tickets(&state.tickets, state, clock, today()).into_iter().map(|ticket| ticket.id.clone()).collect()
    }

    #[test]
    fn sortiert_nach_spalte_faelligkeit_prioritaet_und_board() {
        let tickets = vec![
            ticket("normal", 30),
            with_priority("Critical", ticket("kritisch", 30)),
            Ticket { due: Some(date(9)), ..ticket("überfällig", 30) },
            Ticket { due: NaiveDate::from_ymd_opt(2027, 3, 1), ..ticket("spät", 30) },
            Ticket { column: Some("In Arbeit".into()), ..with_priority("Minor", ticket("arbeit", 30)) },
        ];
        assert_eq!(order(&setup(tickets), &Clock::default()), ["arbeit", "überfällig", "kritisch", "spät", "normal"]);
    }

    #[test]
    fn stellt_bald_faelliges_hinter_faelliges_und_vor_den_rest() {
        let due = |id: &str, day| Ticket { due: Some(date(day)), ..ticket(id, 30) };
        let tickets = vec![with_priority("Critical", ticket("kritisch", 30)), due("samstag", 12), due("sonntag", 13), due("heute", 10)];
        // Bis übermorgen gilt als bald. Der Sonntag liegt dahinter und zählt wie kein Termin, erst die Priorität.
        assert_eq!(order(&setup(tickets), &Clock::default()), ["heute", "samstag", "kritisch", "sonntag"]);
    }

    #[test]
    fn stellt_das_zuletzt_gestoppte_ticket_nach_vorn() {
        let state = setup(vec![ticket("A", 120), ticket("B", 60), Ticket { column: Some("In Arbeit".into()), ..ticket("C", 60) }]);
        assert_eq!(order(&state, &Clock::default()), ["C", "A", "B"]);
        let paused = Clock { latest: Some("B".into()), ..stopped([("B", 20)]) };
        assert_eq!(order(&state, &paused), ["B", "C", "A"]);
        // Gestoppte Zeit allein ändert nichts, und ein Ticket, das nicht dabei ist, auch nicht.
        assert_eq!(order(&state, &stopped([("A", 20)])), ["C", "A", "B"]);
        assert_eq!(order(&state, &Clock { latest: Some("X-1".into()), ..Clock::default() }), ["C", "A", "B"]);
    }

    #[test]
    fn sortiert_nur_und_laesst_nichts_weg() {
        let mut state = setup(vec![ticket("A", 60), Ticket { resolved: true, ..ticket("B", 60) }, ticket("C", 60)]);
        state.complete("C", today());
        assert_eq!(order(&state, &Clock::default()), ["A", "B", "C"]);
        // Sortiert wird, was hineingegeben wird.
        let some = sort_tickets(state.tickets.iter().skip(1), &state, &Clock::default(), today());
        assert_eq!(some.iter().map(|ticket| ticket.id.as_str()).collect::<Vec<_>>(), ["B", "C"]);
    }
}

mod arbeitszeit {
    use super::*;

    fn fixed(id: &str, days: Vec<u32>, start: Minute, end: Minute) -> FixedBlock {
        FixedBlock { id: id.into(), title: id.into(), days, start, end }
    }

    #[test]
    fn rechnet_die_arbeitszeit_ohne_die_pause() {
        // 08:00 bis 17:00, eine Stunde Pause
        assert_eq!(capacity(today(), &Settings::default()), 480);
        let short = Settings { work_start: 9 * 60, work_end: 15 * 60, ..Settings::default() };
        assert_eq!(capacity(today(), &short), 300);
    }

    #[test]
    fn zieht_weitere_feste_zeiten_ab() {
        let mut settings = Settings::default();
        settings.fixed.push(fixed("daily", vec![4], 570, 585));
        assert_eq!(capacity(today(), &settings), 465);
        // Das Daily gilt nur donnerstags.
        assert_eq!(capacity(date(11), &settings), 480);
        // Was sich überschneidet, geht nur einmal ab.
        settings.fixed.push(fixed("essen", vec![4], 11 * 60 + 30, 12 * 60 + 30));
        assert_eq!(capacity(today(), &settings), 435);
    }

    #[test]
    fn zaehlt_feste_zeiten_nur_innerhalb_der_arbeitszeit() {
        let mut settings = Settings { fixed: vec![fixed("früh", vec![4], 7 * 60, 8 * 60 + 30)], ..Settings::default() };
        assert_eq!(capacity(today(), &settings), 510);
        let slots: Vec<_> = fixed_slots(today(), &settings).into_iter().map(|slot| (slot.start, slot.end)).collect();
        assert_eq!(slots, [(480, 510)]);
        // Ganz außerhalb zählt gar nicht, und die Reihenfolge ist die des Tages.
        settings.fixed =
            vec![fixed("abend", vec![4], 18 * 60, 19 * 60), fixed("spät", vec![4], 900, 930), fixed("früh", vec![4], 600, 630)];
        let titles: Vec<_> = fixed_slots(today(), &settings).into_iter().map(|slot| slot.title).collect();
        assert_eq!((titles, capacity(today(), &settings)), (vec!["früh".to_string(), "spät".to_string()], 480));
    }

    #[test]
    fn hat_an_freien_tagen_keine_arbeitszeit() {
        let settings = Settings::default();
        // Samstag und Sonntag
        assert_eq!((capacity(date(12), &settings), capacity(date(13), &settings)), (0, 0));
        assert_eq!(capacity(today(), &Settings { work_days: Vec::new(), ..Settings::default() }), 0);
    }

    #[test]
    fn hat_keine_arbeitszeit_wenn_das_ende_nicht_nach_dem_beginn_liegt() {
        let upside_down = Settings { work_start: 17 * 60, work_end: 8 * 60, ..Settings::default() };
        let none = Settings { work_start: 8 * 60, work_end: 8 * 60, ..Settings::default() };
        assert_eq!((capacity(today(), &upside_down), capacity(today(), &none)), (0, 0));
    }
}

mod eigene_ziele {
    use super::*;

    fn two() -> PlanState {
        setup(vec![Ticket { title: "Suche".into(), ..ticket("A", 60) }, ticket("B", 60)])
    }

    #[test]
    fn stellt_ein_eigenes_ziel_nach_vorn() {
        let mut state = two();
        assert!(!state.has_goals(today()));
        state.set_goals(today(), vec![goal("B")]);
        assert!(state.add_goal(today(), "A"));
        let expected = [Goal { id: "A".into(), title: "Suche".into(), reached: None, own: true }, goal("B")];
        assert_eq!(state.goals_of(today()), expected);
        // Andere Tage bleiben, wie sie sind.
        assert!(state.goals_of(date(11)).is_empty() && !state.has_goals(date(11)));
    }

    #[test]
    fn nimmt_kein_ziel_doppelt_und_keines_das_nicht_auf_dem_board_steht() {
        let mut state = two();
        assert!(!state.add_goal(today(), "X-1"));
        assert!(!state.has_goals(today()), "der Tag gilt weiter als nie vorgeschlagen");
        assert!(state.add_goal(today(), "A") && !state.add_goal(today(), "A"));
        assert_eq!(ids(state.goals_of(today())), ["A"]);
        // An einem anderen Tag kann dasselbe Ticket wieder Ziel sein.
        assert!(state.add_goal(date(11), "A"));
    }

    #[test]
    fn behaelt_den_tag_auch_wenn_das_letzte_ziel_geht() {
        let mut state = two();
        state.add_goal(today(), "A");
        assert!(state.remove_goal(today(), "A"));
        // Leer ist nicht dasselbe wie nie vorgeschlagen: Für diesen Tag schlägt Takt von selbst nichts mehr vor.
        assert!(state.has_goals(today()) && state.goals_of(today()).is_empty());
        assert!(!state.remove_goal(today(), "A"));
        assert!(!state.remove_goal(date(11), "A") && !state.has_goals(date(11)));
    }

    #[test]
    fn legt_die_ziele_eines_tages_fest() {
        let mut state = two();
        let goals = propose(&state, &Clock::default(), today(), DAY, &[]);
        state.set_goals(today(), goals.clone());
        assert_eq!(ids(state.goals_of(today())), ["A", "B"]);
        // Das Board ändert sich, die Ziele nicht. Sie tragen den Titel von damals.
        state.tickets = vec![Ticket { title: "Anders".into(), ..ticket("B", 60) }];
        assert_eq!(state.goals_of(today()), goals);
        state.set_goals(today(), Vec::new());
        assert!(state.has_goals(today()) && state.goals_of(today()).is_empty());
    }
}

mod erreicht {
    use super::*;

    #[test]
    fn gilt_als_erreicht_wenn_abgehakt_oder_in_youtrack_geloest() {
        let mut state = setup(vec![ticket("A", 60), Ticket { resolved: true, ..ticket("B", 60) }]);
        assert!(!is_reached(&goal("A"), &state) && is_reached(&goal("B"), &state));
        state.complete("A", today());
        assert!(is_reached(&goal("A"), &state));
        state.reopen("A");
        assert!(!is_reached(&goal("A"), &state));
    }

    #[test]
    fn reicht_eine_spalte_fuer_erledigtes_allein_nicht() {
        let settings = Settings { column_roles: [("Offen".to_string(), ColumnRole::Skip)].into(), ..Settings::default() };
        let state = setup_with(vec![Ticket { column: Some("Fertig".into()), ..ticket("A", 60) }, ticket("B", 60)], settings);
        // Vorgeschlagen wird beides nicht mehr, erreicht ist es erst, wenn YouTrack es als gelöst meldet.
        assert!(suggest(&state, DAY).is_empty());
        assert!(!is_reached(&goal("A"), &state) && !is_reached(&goal("B"), &state));
    }

    #[test]
    fn ist_nicht_erreicht_wenn_das_ticket_vom_board_verschwunden_ist() {
        let mut state = setup(vec![ticket("A", 60)]);
        state.complete("A", today());
        state.tickets.clear();
        assert!(!is_reached(&goal("A"), &state));
    }

    #[test]
    fn haelt_sich_an_das_was_beim_tageswechsel_festgehalten_wurde() {
        let mut state = setup(vec![ticket("A", 60)]);
        state.complete("A", today());
        // Gestern nicht geschafft bleibt nicht geschafft, auch wenn das Ticket heute abgehakt wird.
        assert!(!is_reached(&Goal { reached: Some(false), ..goal("A") }, &state));
        // Und geschafft bleibt geschafft, auch wenn das Ticket längst vom Board ist.
        assert!(is_reached(&Goal { reached: Some(true), ..goal("X-1") }, &state));
    }
}

mod uebertrag {
    use super::*;

    #[test]
    fn nimmt_eigene_unerreichte_ziele_mit_in_den_naechsten_tag() {
        let tickets = vec![
            Ticket { title: "Neuer Titel".into(), ..ticket("A", 60) },
            ticket("B", 60),
            ticket("C", 60),
            Ticket { resolved: true, ..ticket("D", 60) },
            Ticket { column: Some("Fertig".into()), ..ticket("E", 60) },
        ];
        let mut state = setup(tickets);
        state.set_goals(date(9), vec![own("A"), goal("B"), own("C"), own("D"), own("E"), own("X-1")]);
        state.complete("C", date(9));
        // B war ein Vorschlag von Takt, C und D sind erreicht, E ist geschlossen, X-1 ist vom Board verschwunden.
        assert_eq!(carried(&state, today()), [Goal { id: "A".into(), title: "Neuer Titel".into(), reached: None, own: true }]);
    }

    #[test]
    fn schaut_nur_auf_den_letzten_tag_mit_zielen_davor() {
        let mut state = setup(vec![ticket("A", 60), ticket("B", 60), ticket("C", 60)]);
        state.set_goals(date(4), vec![own("A")]);
        state.set_goals(date(8), vec![own("B")]);
        state.set_goals(date(10), vec![own("C")]);
        assert!(carried(&state, date(4)).is_empty());
        assert_eq!(ids(&carried(&state, date(8))), ["A"]);
        assert_eq!(ids(&carried(&state, date(10))), ["B"]);
        assert_eq!(ids(&carried(&state, date(14))), ["C"]);
        // Ein Tag, an dem alle Ziele entfernt wurden, gibt nichts weiter.
        state.set_goals(date(9), Vec::new());
        assert!(carried(&state, date(10)).is_empty());
    }

    #[test]
    fn nimmt_mit_was_beim_tageswechsel_als_verfehlt_festgehalten_wurde() {
        let mut state = setup(vec![ticket("A", 60), ticket("B", 60)]);
        state.set_goals(date(9), vec![own("A"), own("B")]);
        state.complete("B", date(9));
        state.start_day(today());
        // B wird heute wieder geöffnet. Das Ziel von gestern war trotzdem erreicht.
        state.reopen("B");
        assert_eq!(carried(&state, today()), [own("A")]);
    }
}

mod tageswechsel {
    use super::*;

    fn reached(state: &PlanState, day: u32) -> Vec<Option<bool>> {
        state.goals_of(date(day)).iter().map(|goal| goal.reached).collect()
    }

    #[test]
    fn haelt_fuer_vergangene_tage_fest_was_erreicht_wurde() {
        let mut state = setup(vec![ticket("A", 60), ticket("B", 60), ticket("C", 60)]);
        state.set_goals(date(8), vec![goal("A"), goal("B")]);
        state.set_goals(date(9), vec![own("A"), own("X-1")]);
        state.set_goals(date(10), vec![goal("A"), goal("C")]);
        state.complete("A", date(9));
        state.start_day(date(10));
        assert_eq!(reached(&state, 8), [Some(true), Some(false)]);
        assert_eq!(reached(&state, 9), [Some(true), Some(false)]);
        // Heute läuft noch.
        assert_eq!(reached(&state, 10), [None, None]);

        // Festgehalten wird einmal. Was danach mit den Tickets geschieht, ändert vergangene Tage nicht mehr.
        state.complete("B", date(10));
        state.reopen("A");
        state.start_day(date(10));
        state.start_day(date(11));
        assert_eq!(reached(&state, 8), [Some(true), Some(false)]);
        assert_eq!(reached(&state, 10), [Some(false), Some(false)]);
        // Sonst bleibt jedes Ziel, wie es war, und abgehakt bleibt abgehakt.
        assert_eq!(state.goals_of(date(9)), [Goal { reached: Some(true), ..own("A") }, Goal { reached: Some(false), ..own("X-1") }]);
        assert_eq!(state.adjust.done.keys().collect::<Vec<_>>(), ["B"]);
    }

    #[test]
    fn holt_nach_was_in_youtrack_schon_am_tag_selbst_geloest_war() {
        // Am Abend des 9. zuletzt gelesen, danach wurde A in YouTrack gelöst. Am Morgen weiß Takt das noch nicht.
        let mut state = setup(vec![ticket("A", 60), ticket("B", 60), ticket("C", 60)]);
        state.set_goals(date(9), vec![goal("A"), goal("B"), goal("C"), goal("X-1")]);
        state.start_day(date(10));
        assert_eq!(reached(&state, 9), [Some(false); 4]);

        let solved = |id: &str, day| Ticket { resolved: true, resolved_on: Some(date(day)), ..ticket(id, 60) };
        // B wurde erst heute gelöst: Das Ziel von gestern blieb offen. Ohne Tag der Lösung bleibt es beim Festgehaltenen.
        state.tickets = vec![solved("A", 9), solved("B", 10), Ticket { resolved: true, ..ticket("C", 60) }];
        state.set_goals(date(10), vec![goal("A")]);
        state.confirm_goals(date(10));
        assert_eq!(reached(&state, 9), [Some(true), Some(false), Some(false), Some(false)]);
        // Heute läuft noch, hier wird nichts festgehalten.
        assert_eq!(reached(&state, 10), [None]);
    }

    #[test]
    fn nimmt_die_ziele_eines_tages_ganz_weg() {
        let mut state = setup(vec![ticket("A", 60)]);
        state.set_goals(date(10), vec![]);
        assert!(state.has_goals(date(10)));
        state.clear_goals(date(10));
        assert!(!state.has_goals(date(10)));
    }

    #[test]
    fn vergisst_ziele_die_aelter_als_neunzig_tage_sind() {
        let mut state = setup(vec![ticket("A", 60)]);
        let (kept, dropped) = (add_days(today(), -90), add_days(today(), -91));
        state.set_goals(kept, vec![goal("A")]);
        state.set_goals(dropped, vec![goal("A")]);
        state.complete("A", dropped);
        state.start_day(today());
        assert!(state.has_goals(kept) && !state.has_goals(dropped));
        // Abgehakt bleibt abgehakt, egal wie lange es her ist.
        assert_eq!(state.adjust.done.get("A"), Some(&DoneMark { date: dropped }));
    }
}

mod gespeichert {
    use super::*;

    #[test]
    fn liest_einen_alten_stand_ohne_ziele() {
        let old = r#"{
            "front": ["WEB-412"],
            "pins": { "APP-87": { "date": "2026-12-10", "start": 600, "at": 1 } },
            "planned": { "WEB-420": { "minutes": 90, "estimate": 45, "spent": 0 } },
            "hidden": ["OPS-29"],
            "done": { "WEB-377": { "date": "2026-12-09" } }
        }"#;
        let adjust: Adjust = serde_json::from_str(old).unwrap();
        assert_eq!(adjust.done.get("WEB-377"), Some(&DoneMark { date: date(9) }));
        assert!(adjust.goals.is_empty());
    }

    #[test]
    fn speichert_ziele_unter_ihrem_tag() {
        let mut adjust = Adjust::default();
        adjust
            .goals
            .insert(date(9), vec![Goal { id: "WEB-412".into(), title: "Sitzung läuft ab".into(), reached: Some(false), own: true }]);
        // Ein Tag ohne Ziele steht trotzdem da: An ihm wurden alle entfernt.
        adjust.goals.insert(date(10), Vec::new());
        let json = serde_json::to_string(&adjust).unwrap();
        let expected = r#""goals":{"2026-12-09":[{"id":"WEB-412","title":"Sitzung läuft ab","reached":false,"own":true}],"2026-12-10":[]}"#;
        assert!(json.contains(expected), "{json}");
        assert_eq!(serde_json::from_str::<Adjust>(&json).unwrap(), adjust);
    }

    #[test]
    fn liest_ziele_denen_felder_fehlen() {
        let adjust: Adjust =
            serde_json::from_str(r#"{ "goals": { "2026-12-10": [{ "id": "A" }, { "id": "B", "reached": null, "own": true }] } }"#).unwrap();
        let expected = [Goal { id: "A".into(), ..Goal::default() }, Goal { id: "B".into(), own: true, ..Goal::default() }];
        assert_eq!(adjust.goals[&today()], expected);
    }

    #[test]
    fn liest_tickets_mit_und_ohne_anlagedatum() {
        let old: Ticket = serde_json::from_str(r#"{ "id": "A", "title": "Suche", "boardIndex": 3 }"#).unwrap();
        assert_eq!((old.created, old.board_index), (None, 3));
        let new: Ticket = serde_json::from_str(r#"{ "id": "A", "created": "2026-12-07" }"#).unwrap();
        assert_eq!(new.created, Some(date(7)));
        assert!(serde_json::to_string(&new).unwrap().contains(r#""created":"2026-12-07""#));
    }
}
