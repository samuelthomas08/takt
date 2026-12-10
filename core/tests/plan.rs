//! Der Plan: von der ersten Verteilung über die laufende Uhr bis zu den eigenen Eingriffen.

use chrono::NaiveDate;
use takt_core::planner::{Plan, Source, build_plan};
use takt_core::time::{clock, parse_clock};
use takt_core::types::*;

const THURSDAY: u32 = 10;

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn minute(time: &str) -> Minute {
    parse_clock(time).unwrap()
}

fn on(day: u32, time: &str) -> Moment {
    Moment { date: date(day), minute: minute(time) }
}

fn at(time: &str) -> Moment {
    on(THURSDAY, time)
}

fn ticket(id: &str, estimate: Minute) -> Ticket {
    Ticket { id: id.into(), title: id.into(), column: Some("Offen".into()), estimate: Some(estimate), ..Ticket::default() }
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

/// Die Uhr läuft seit `since` auf `id`. Davor war an dem Ticket schon `before` Minuten gestoppt.
fn running(id: &str, since: &str, before: Minute, now: Moment) -> Clock {
    let since = at(since);
    Clock { tracked: [(id.to_string(), before + now.minute - since.minute)].into(), running: Some((id.into(), since)), latest: None }
}

/// „A 08:00-10:00, B 10:00-12:00“
fn show_day(plan: &Plan, day: usize) -> String {
    let segments = plan.days[day].segments.iter();
    segments.map(|s| format!("{} {}-{}", s.id, clock(s.start), clock(s.end))).collect::<Vec<_>>().join(", ")
}

/// Der heutige Plan um diese Zeit, ohne dass je eine Uhr lief
fn show(state: &PlanState, time: &str) -> String {
    show_with(state, &Clock::default(), time)
}

fn show_with(state: &PlanState, clock: &Clock, time: &str) -> String {
    show_day(&build_plan(state, clock, at(time)), 0)
}

fn daily(start: &str, end: &str) -> FixedBlock {
    FixedBlock { id: "d".into(), title: "Daily".into(), days: vec![4], start: minute(start), end: minute(end) }
}

fn changed(state: &PlanState, change: impl FnOnce(&mut PlanState)) -> PlanState {
    let mut state = state.clone();
    change(&mut state);
    state
}

mod tagesplan {
    use super::*;

    #[test]
    fn reiht_tickets_auf_und_laesst_die_pause_frei() {
        let state = setup(vec![ticket("A", 180), ticket("B", 120)]);
        assert_eq!(show(&state, "08:00"), "A 08:00-11:00, B 11:00-12:00, B 13:00-14:00");
    }

    #[test]
    fn schiebt_was_nicht_passt_auf_den_naechsten_arbeitstag() {
        let plan = build_plan(&setup(vec![ticket("A", 480), ticket("B", 480), ticket("C", 60)]), &Clock::default(), at("08:00"));
        let dates: Vec<_> = plan.days.iter().take(3).map(|d| d.date).collect();
        assert_eq!(dates, [date(10), date(11), date(14)]);
        assert_eq!(show_day(&plan, 1), "B 08:00-12:00, B 13:00-17:00");
        assert_eq!(show_day(&plan, 2), "C 08:00-09:00");
    }

    #[test]
    fn beginnt_immer_bei_jetzt_und_nimmt_nichts_an() {
        let state = setup(vec![ticket("A", 60), ticket("B", 60)]);
        assert_eq!(show(&state, "07:30"), "A 08:00-09:00, B 09:00-10:00");
        assert_eq!(show(&state, "09:07"), "A 09:05-10:05, B 10:05-11:05");
        // Ohne Uhr ist nichts geschafft: Eine Stunde später steht derselbe Plan eine Stunde später.
        assert_eq!(show(&state, "10:07"), "A 10:05-11:05, B 11:05-12:00, B 13:00-13:05");
    }

    #[test]
    fn plant_nach_feierabend_und_am_wochenende_den_naechsten_arbeitstag() {
        let state = setup(vec![ticket("A", 60)]);
        let evening = build_plan(&state, &Clock::default(), at("18:30"));
        assert_eq!((show_day(&evening, 0).as_str(), show_day(&evening, 1).as_str()), ("", "A 08:00-09:00"));

        let saturday = build_plan(&state, &Clock::default(), on(12, "10:00"));
        assert_eq!(saturday.days[1].date, date(14));
        assert_eq!(show_day(&saturday, 1), "A 08:00-09:00");
    }

    #[test]
    fn sortiert_nach_spalte_faelligkeit_prioritaet_und_board() {
        let tickets = vec![
            ticket("normal", 30),
            Ticket { priority: Some("Critical".into()), ..ticket("kritisch", 30) },
            Ticket { due: Some(date(9)), ..ticket("überfällig", 30) },
            Ticket { due: NaiveDate::from_ymd_opt(2027, 3, 1), ..ticket("spät", 30) },
            Ticket { column: Some("In Arbeit".into()), priority: Some("Minor".into()), ..ticket("arbeit", 30) },
        ];
        let plan = build_plan(&setup(tickets), &Clock::default(), at("08:00"));
        let order: Vec<_> = plan.days[0].segments.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(order, ["arbeit", "überfällig", "kritisch", "spät", "normal"]);
    }

    #[test]
    fn laesst_erledigte_spalten_und_geloeste_tickets_weg() {
        let tickets = vec![
            Ticket { column: Some("Fertig".into()), ..ticket("A", 60) },
            Ticket { resolved: true, ..ticket("B", 60) },
            ticket("C", 60),
        ];
        assert_eq!(show(&setup(tickets), "08:00"), "C 08:00-09:00");
    }

    #[test]
    fn plant_nur_den_rest_wenn_in_youtrack_schon_zeit_gebucht_ist() {
        let tickets = vec![
            Ticket { spent: Some(180), ..ticket("A", 240) },
            Ticket { spent: Some(90), ..ticket("B", 60) },
            Ticket { estimate: None, ..ticket("C", 0) },
        ];
        let state = setup(tickets);
        assert_eq!(show(&state, "08:00"), "A 08:00-09:00, B 09:00-09:30, C 09:30-10:30");
        let effort = build_plan(&state, &Clock::default(), at("08:00")).effort;
        assert!(effort["B"].over);
        assert_eq!(effort["C"].source, Source::Default);
    }

    #[test]
    fn fuellt_winzige_luecken_nicht_mit_teilstuecken() {
        let settings = Settings { fixed: vec![daily("08:20", "08:30")], ..Settings::default() };
        assert_eq!(show(&setup_with(vec![ticket("A", 60)], settings), "08:00"), "A 08:30-09:30");
    }

    #[test]
    fn meldet_was_nicht_mehr_hineinpasst() {
        let state = setup(vec![ticket("A", 100 * 480), ticket("B", 60)]);
        assert_eq!(build_plan(&state, &Clock::default(), at("08:00")).overflow, ["A", "B"]);
    }

    #[test]
    fn kommt_ohne_arbeitstage_zurecht() {
        let settings = Settings { work_days: Vec::new(), ..Settings::default() };
        assert_eq!(build_plan(&setup_with(vec![ticket("A", 60)], settings), &Clock::default(), at("08:00")).days.len(), 1);
    }

    #[test]
    fn zaehlt_heute_nur_was_noch_vor_einem_liegt() {
        let state = setup(vec![ticket("A", 120)]);
        let morning = &build_plan(&state, &Clock::default(), at("08:00")).days[0];
        assert_eq!((morning.planned, morning.capacity), (120, 480));
        // Um drei sind noch zwei Stunden Arbeitszeit übrig, und die sind verplant.
        let afternoon = &build_plan(&state, &Clock::default(), at("15:00")).days[0];
        assert_eq!((afternoon.planned, afternoon.capacity), (120, 120));
    }
}

mod mit_der_uhr {
    use super::*;

    fn three() -> PlanState {
        setup(vec![ticket("A", 120), ticket("B", 60), ticket("C", 60)])
    }

    #[test]
    fn stellt_das_laufende_ticket_nach_vorn_egal_was_der_rang_sagt() {
        // Dem Rang nach käme A zuerst. Die Uhr läuft aber seit 09:35 auf B.
        let now = at("10:07");
        let plan = build_plan(&three(), &running("B", "09:35", 0, now), now);
        assert_eq!(show_day(&plan, 0), "B 09:35-10:35, A 10:35-12:00, A 13:00-13:35, C 13:35-14:35");
        let flags: Vec<_> = plan.days[0].segments.iter().map(|s| (s.id.as_str(), s.running)).collect();
        assert_eq!(flags, [("B", true), ("A", false), ("A", false), ("C", false)]);
    }

    #[test]
    fn laesst_das_ende_des_laufenden_blocks_stehen_waehrend_die_zeit_vergeht() {
        let state = three();
        for time in ["09:36", "09:44", "10:00", "10:07", "10:29", "10:32"] {
            let plan = show_with(&state, &running("B", "09:33", 0, at(time)), time);
            assert!(plan.starts_with("B 09:30-10:35, A 10:35-"), "{time}: {plan}");
        }
    }

    #[test]
    fn plant_weiter_ein_stueck_ein_wenn_die_schaetzung_aufgebraucht_ist() {
        let now = at("11:00");
        let plan = build_plan(&three(), &running("B", "09:35", 0, now), now);
        assert_eq!(show_day(&plan, 0), "B 09:35-11:30, A 11:30-12:00, A 13:00-14:30, C 14:30-15:30");
        assert!(plan.effort["B"].over);
    }

    #[test]
    fn zieht_gestoppte_zeit_sofort_ab() {
        let state = three();
        assert_eq!(show_with(&state, &stopped([("A", 45)]), "08:00"), "A 08:00-09:15, B 09:15-10:15, C 10:15-11:15");
        // Auch die Zeit, die gestern gestoppt und noch nicht gebucht wurde, zählt.
        assert_eq!(show_with(&state, &stopped([("A", 90), ("B", 20)]), "08:00"), "A 08:00-08:30, B 08:30-09:10, C 09:10-10:10");
    }

    #[test]
    fn zaehlt_gestoppte_und_gebuchte_zeit_nicht_doppelt() {
        let booked = |spent| setup(vec![Ticket { spent: Some(spent), ..ticket("A", 120) }]);
        // 60 Minuten gestoppt und dieselben 60 in YouTrack gebucht: Es bleiben 60.
        assert_eq!(show_with(&booked(60), &stopped([("A", 60)]), "10:00"), "A 10:00-11:00");
        // Es gilt, was mehr ist.
        assert_eq!(show_with(&booked(90), &stopped([("A", 60)]), "10:00"), "A 10:00-10:30");
        assert_eq!(show_with(&booked(30), &stopped([("A", 60)]), "10:00"), "A 10:00-11:00");
    }

    #[test]
    fn zieht_bei_tickets_ohne_schaetzung_nur_gestoppte_zeit_ab() {
        let state = setup(vec![Ticket { estimate: None, spent: Some(300), ..ticket("A", 0) }]);
        assert_eq!(show(&state, "10:00"), "A 10:00-11:00");
        assert_eq!(show_with(&state, &stopped([("A", 40)]), "10:00"), "A 10:00-10:20");
    }

    #[test]
    fn plant_den_rest_morgen_wenn_abends_noch_die_uhr_laeuft() {
        let now = at("17:40");
        let plan = build_plan(&three(), &running("A", "17:10", 0, now), now);
        assert_eq!(show_day(&plan, 0), "A 17:10-17:40");
        assert_eq!(show_day(&plan, 1), "A 08:00-09:30, B 09:30-10:30, C 10:30-11:30");
        // Was heute schon gearbeitet ist, zählt nicht als verplant.
        assert_eq!(plan.days[0].planned, 0);
    }

    #[test]
    fn macht_nach_einer_pause_mit_dem_zuletzt_gestoppten_ticket_weiter() {
        let state = three();
        let paused = Clock { latest: Some("B".into()), ..stopped([("B", 20)]) };
        assert_eq!(show_with(&state, &paused, "08:30"), "B 08:30-09:10, A 09:10-11:10, C 11:10-12:00, C 13:00-13:10");
        // Was man selbst auf „Als Nächstes“ setzt, geht vor.
        let chosen = changed(&state, |s| s.move_to_front("C"));
        assert_eq!(show_with(&chosen, &paused, "08:30"), "C 08:30-09:30, B 09:30-10:10, A 10:10-12:00, A 13:00-13:10");
    }

    #[test]
    fn kuemmert_sich_nicht_um_uhren_auf_tickets_die_nicht_im_plan_stehen() {
        let mut state = three();
        state.complete("B", date(THURSDAY));
        let now = at("10:07");
        assert_eq!(show_with(&state, &running("B", "09:35", 0, now), "10:07"), "A 10:05-12:00, A 13:00-13:05, C 13:05-14:05");
        assert_eq!(show_with(&state, &running("X-1", "09:35", 0, now), "10:07"), "A 10:05-12:00, A 13:00-13:05, C 13:05-14:05");
    }
}

mod eigene_eingriffe {
    use super::*;

    fn two() -> PlanState {
        setup(vec![ticket("A", 120), ticket("B", 60)])
    }

    #[test]
    fn hakt_ab_und_oeffnet_wieder() {
        let done = changed(&two(), |s| s.complete("A", date(THURSDAY)));
        assert_eq!(show(&done, "09:10"), "B 09:10-10:10");
        assert_eq!(show(&changed(&done, |s| s.reopen("A")), "09:10"), "A 09:10-11:10, B 11:10-12:00, B 13:00-13:10");
    }

    #[test]
    fn pinnt_ein_ticket_auf_eine_uhrzeit() {
        let mut state = two();
        state.pin("B", date(THURSDAY), minute("09:00"), at("07:30"), 1);
        assert_eq!(show(&state, "07:30"), "A 08:00-09:00, B 09:00-10:00, A 10:00-11:00");
        state.unpin("B");
        assert_eq!(show(&state, "07:30"), "A 08:00-10:00, B 10:00-11:00");
    }

    #[test]
    fn legt_heute_nichts_in_die_vergangenheit() {
        let state = changed(&two(), |s| s.pin("B", date(THURSDAY), minute("08:20"), at("09:32"), 1));
        assert_eq!(show(&state, "09:32"), "B 09:30-10:30, A 10:30-12:00, A 13:00-13:30");
    }

    #[test]
    fn laesst_das_laufende_ticket_vorn_auch_wenn_ein_anderes_auf_jetzt_gelegt_wird() {
        let now = at("09:00");
        let state = changed(&two(), |s| s.pin("B", date(THURSDAY), minute("09:00"), now, 1));
        assert_eq!(show_with(&state, &running("A", "08:00", 0, now), "09:00"), "A 08:00-10:00, B 10:00-11:00");
    }

    #[test]
    fn vergisst_den_pin_wenn_der_tag_vorbei_ist() {
        let mut state = two();
        state.pin("B", date(11), minute("10:00"), at("08:00"), 1);
        assert_eq!(show_day(&build_plan(&state, &Clock::default(), at("08:00")), 1), "B 10:00-11:00");
        state.start_day(date(14));
        assert!(state.adjust.pins.is_empty());
    }

    #[test]
    fn beginnt_genau_dort_wo_man_es_hinlegt() {
        let late = changed(&two(), |s| s.pin("B", date(THURSDAY), minute("16:45"), at("08:30"), 1));
        assert_eq!(show(&late, "08:30"), "A 08:30-10:30, B 16:45-17:00");
    }

    #[test]
    fn gibt_dem_letzten_griff_vorrang() {
        let stacked = changed(&two(), |s| {
            s.pin("A", date(THURSDAY), minute("09:00"), at("07:30"), 1);
            s.pin("B", date(THURSDAY), minute("10:00"), at("07:30"), 2);
        });
        assert_eq!(show(&stacked, "07:30"), "A 09:00-10:00, B 10:00-11:00, A 11:00-12:00");
    }

    #[test]
    fn nimmt_als_naechstes_direkt_nach_dem_laufenden_ticket() {
        let state = changed(&setup(vec![ticket("A", 60), ticket("B", 60), ticket("C", 60)]), |s| s.move_to_front("C"));
        assert_eq!(show(&state, "08:00"), "C 08:00-09:00, A 09:00-10:00, B 10:00-11:00");
        let now = at("08:20");
        assert_eq!(show_with(&state, &running("A", "08:00", 0, now), "08:20"), "A 08:00-09:00, C 09:00-10:00, B 10:00-11:00");
    }

    #[test]
    fn haelt_die_eigene_planzeit_bis_youtrack_neu_schaetzt() {
        let shorter = changed(&two(), |s| s.set_planned("A", 60, &Clock::default()));
        assert_eq!(show(&shorter, "08:00"), "A 08:00-09:00, B 09:00-10:00");

        let mut longer = changed(&two(), |s| s.set_planned("A", 180, &Clock::default()));
        assert_eq!(show(&longer, "08:00"), "A 08:00-11:00, B 11:00-12:00");
        longer.tickets[0].estimate = Some(150);
        assert_eq!(show(&longer, "08:00"), "A 08:00-10:30, B 10:30-11:30");
    }

    #[test]
    fn rechnet_die_eigene_planzeit_ab_dem_moment_in_dem_sie_gesetzt_wurde() {
        // Nach 30 gestoppten Minuten heißt „noch 60“: eine Stunde ab jetzt. Weitere gestoppte Zeit geht davon ab.
        let state = changed(&two(), |s| s.set_planned("A", 60, &stopped([("A", 30)])));
        assert_eq!(show_with(&state, &stopped([("A", 30)]), "09:00"), "A 09:00-10:00, B 10:00-11:00");
        assert_eq!(show_with(&state, &stopped([("A", 50)]), "09:20"), "A 09:20-10:00, B 10:00-11:00");
    }

    #[test]
    fn laesst_neue_feste_zeiten_sofort_gelten() {
        let mut state = two();
        state.settings.fixed.push(daily("09:30", "09:45"));
        assert_eq!(show(&state, "08:40"), "A 08:40-09:30, A 09:45-10:55, B 10:55-11:55");

        let later = PlanState { settings: Settings { work_start: minute("09:00"), ..Settings::default() }, ..two() };
        assert_eq!(show(&later, "07:30"), "A 09:00-11:00, B 11:00-12:00");
    }

    #[test]
    fn blendet_tickets_aus() {
        let state = changed(&two(), |s| s.hide("A"));
        assert_eq!(show(&state, "08:30"), "B 08:30-09:30");
        assert_eq!(show(&changed(&state, |s| s.unhide("A")), "08:30"), "A 08:30-10:30, B 10:30-11:30");
    }
}
