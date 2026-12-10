//! Der geplante Tag, von der ersten Verteilung bis zu allem, was unterwegs dazwischenkommt.

use chrono::NaiveDate;
use takt_core::day::left_over;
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

fn setup_with(mut tickets: Vec<Ticket>, now: Moment, settings: Settings) -> PlanState {
    for (index, ticket) in tickets.iter_mut().enumerate() {
        ticket.board_index = index;
    }
    PlanState::new(tickets, settings, Adjust::default(), now)
}

fn setup(tickets: Vec<Ticket>, time: &str) -> PlanState {
    setup_with(tickets, at(time), Settings::default())
}

/// „A 08:00-10:00, B 10:00-12:00*“, der Stern steht für erledigt.
fn show_day(plan: &Plan, day: usize) -> String {
    let segments = plan.days[day].segments.iter();
    segments
        .map(|s| format!("{} {}-{}{}", s.id, clock(s.start), clock(s.end), if s.done { "*" } else { "" }))
        .collect::<Vec<_>>()
        .join(", ")
}

fn show(state: &PlanState) -> String {
    show_day(&build_plan(state), 0)
}

fn daily(start: &str, end: &str) -> FixedBlock {
    FixedBlock { id: "d".into(), title: "Daily".into(), days: vec![4], start: minute(start), end: minute(end) }
}

/// Wendet eine Änderung an und zeigt, was dabei herauskommt. Der Ausgangszustand bleibt, wie er war.
fn after(state: &PlanState, change: impl FnOnce(&mut PlanState)) -> String {
    show(&changed(state, change))
}

fn changed(state: &PlanState, change: impl FnOnce(&mut PlanState)) -> PlanState {
    let mut state = state.clone();
    change(&mut state);
    state
}

/// Die Tickets des Zustands, eines davon verändert
fn edited(state: &PlanState, id: &str, change: impl FnOnce(&mut Ticket)) -> Vec<Ticket> {
    let mut tickets = state.tickets.clone();
    change(tickets.iter_mut().find(|t| t.id == id).unwrap());
    tickets
}

mod tagesplan {
    use super::*;

    #[test]
    fn reiht_tickets_auf_und_laesst_die_pause_frei() {
        let state = setup(vec![ticket("A", 180), ticket("B", 120)], "08:00");
        assert_eq!(show(&state), "A 08:00-11:00, B 11:00-12:00, B 13:00-14:00");
    }

    #[test]
    fn schiebt_was_nicht_passt_auf_den_naechsten_arbeitstag() {
        let plan = build_plan(&setup(vec![ticket("A", 480), ticket("B", 480), ticket("C", 60)], "08:00"));
        let dates: Vec<_> = plan.days.iter().take(3).map(|d| d.date).collect();
        assert_eq!(dates, [date(10), date(11), date(14)]);
        assert_eq!(show_day(&plan, 1), "B 08:00-12:00, B 13:00-17:00");
        assert_eq!(show_day(&plan, 2), "C 08:00-09:00");
    }

    #[test]
    fn beginnt_bei_jetzt_wenn_die_app_spaeter_geoeffnet_wird() {
        assert_eq!(show(&setup(vec![ticket("A", 60)], "09:07")), "A 09:00-10:00");
    }

    #[test]
    fn plant_nach_feierabend_und_am_wochenende_den_naechsten_arbeitstag() {
        let evening = build_plan(&setup(vec![ticket("A", 60)], "18:30"));
        assert_eq!((show_day(&evening, 0).as_str(), show_day(&evening, 1).as_str()), ("", "A 08:00-09:00"));

        let saturday = build_plan(&setup_with(vec![ticket("A", 60)], on(12, "10:00"), Settings::default()));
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
        let plan = build_plan(&setup(tickets, "08:00"));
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
        assert_eq!(show(&setup(tickets, "08:00")), "C 08:00-09:00");
    }

    #[test]
    fn plant_nur_den_rest_wenn_schon_zeit_erfasst_ist() {
        let tickets = vec![
            Ticket { spent: Some(180), ..ticket("A", 240) },
            Ticket { spent: Some(90), ..ticket("B", 60) },
            Ticket { estimate: None, ..ticket("C", 0) },
        ];
        let state = setup(tickets, "08:00");
        assert_eq!(show(&state), "A 08:00-09:00, B 09:00-09:30, C 09:30-10:30");
        let effort = build_plan(&state).effort;
        assert!(effort["B"].over);
        assert_eq!(effort["C"].source, Source::Default);
    }

    #[test]
    fn fuellt_winzige_luecken_nicht_mit_teilstuecken() {
        let settings = Settings { fixed: vec![daily("08:20", "08:30")], ..Settings::default() };
        assert_eq!(show(&setup_with(vec![ticket("A", 60)], at("08:00"), settings)), "A 08:30-09:30");
    }

    #[test]
    fn meldet_was_nicht_mehr_hineinpasst() {
        let state = setup(vec![ticket("A", 100 * 480), ticket("B", 60)], "08:00");
        assert_eq!(build_plan(&state).overflow, ["A", "B"]);
    }

    #[test]
    fn kommt_ohne_arbeitstage_zurecht() {
        let settings = Settings { work_days: Vec::new(), ..Settings::default() };
        assert_eq!(build_plan(&setup_with(vec![ticket("A", 60)], at("08:00"), settings)).days.len(), 1);
    }
}

mod waehrend_des_tages {
    use super::*;

    fn three() -> PlanState {
        setup(vec![ticket("A", 120), ticket("B", 60), ticket("C", 60)], "08:00")
    }

    #[test]
    fn zieht_nach_wenn_das_laufende_ticket_frueher_fertig_ist() {
        assert_eq!(after(&three(), |s| s.complete("A", at("09:13"))), "A 08:00-09:10*, B 09:10-10:10, C 10:10-11:10");
    }

    #[test]
    fn laesst_das_laufende_ticket_stehen_wenn_ein_anderes_abgehakt_wird() {
        assert_eq!(after(&three(), |s| s.complete("B", at("09:13"))), "A 08:00-10:00, C 10:00-11:00");
        assert_eq!(after(&three(), |s| s.complete("A", at("10:20"))), "A 08:00-10:00*, B 10:00-11:00, C 11:00-12:00");
    }

    #[test]
    fn oeffnet_abgehakte_tickets_wieder() {
        let reopened = after(&three(), |s| {
            s.complete("A", at("09:00"));
            s.reopen("A", at("09:00"));
        });
        assert_eq!(reopened, "A 08:00-10:00, B 10:00-11:00, C 11:00-12:00");
    }

    #[test]
    fn verdraengt_das_laufende_ticket_nicht_durch_ein_neues_dringendes() {
        let state = three();
        let mut tickets = state.tickets.clone();
        tickets.insert(0, Ticket { priority: Some("Show-stopper".into()), ..ticket("X", 60) });
        let next = after(&state, |s| s.apply_tickets(tickets, at("09:10")));
        assert_eq!(next, "A 08:00-10:00, X 10:00-11:00, B 11:00-12:00, C 13:00-14:00");
    }

    #[test]
    fn hakt_ab_was_in_youtrack_erledigt_wurde() {
        let state = three();
        let tickets = edited(&state, "A", |t| t.column = Some("Erledigt".into()));
        let next = after(&state, |s| s.apply_tickets(tickets, at("09:30")));
        assert_eq!(next, "A 08:00-09:30*, B 09:30-10:30, C 10:30-11:30");
    }

    #[test]
    fn entfernt_tickets_die_nicht_mehr_auf_dem_board_sind() {
        let state = three();
        let tickets = state.tickets[1..].to_vec();
        assert_eq!(after(&state, |s| s.apply_tickets(tickets, at("09:30"))), "B 09:30-10:30, C 10:30-11:30");
    }

    #[test]
    fn verkuerzt_heutige_bloecke_nicht_wenn_tagsueber_zeit_erfasst_wird() {
        let state = three();
        let tickets = edited(&state, "A", |t| t.spent = Some(60));
        let next = after(&state, |s| s.apply_tickets(tickets, at("09:30")));
        assert_eq!(next, "A 08:00-10:00, B 10:00-11:00, C 11:00-12:00");
    }

    #[test]
    fn passt_das_laufende_ticket_an_die_neue_schaetzung_an() {
        let state = three();
        let more = edited(&state, "A", |t| t.estimate = Some(180));
        let next = after(&state, |s| s.apply_tickets(more, at("09:30")));
        assert_eq!(next, "A 08:00-11:00, B 11:00-12:00, C 13:00-14:00");

        let less = edited(&state, "A", |t| t.estimate = Some(90));
        let next = after(&state, |s| s.apply_tickets(less.clone(), at("08:40")));
        assert_eq!(next, "A 08:00-09:30, B 09:30-10:30, C 10:30-11:30");
        let next = after(&state, |s| s.apply_tickets(less, at("09:50")));
        assert_eq!(next, "A 08:00-09:50, B 09:50-10:50, C 10:50-11:50");
    }

    #[test]
    fn erkennt_liegengebliebenes_und_plant_es_ab_jetzt_neu() {
        let state = three();
        assert_eq!(left_over(&build_plan(&state), at("10:30")), ["A"]);
        // Vom laufenden B zählt die halbe Stunde, A bekommt wieder seine zwei Stunden.
        let next = after(&state, |s| s.replan(at("10:30")));
        assert_eq!(next, "B 10:00-11:00, A 11:00-12:00, A 13:00-14:00, C 14:00-15:00");
    }

    #[test]
    fn zaehlt_erfasste_zeit_beim_neuplanen_nicht_doppelt() {
        let state = setup(vec![ticket("A", 120)], "08:00");
        let logged = edited(&state, "A", |t| t.spent = Some(60));
        let mut again = changed(&state, |s| {
            s.apply_tickets(logged.clone(), at("09:00"));
            s.replan(at("09:00"));
        });
        assert_eq!(show(&again), "A 08:00-10:00");
        // Auch spätere Abgleiche dürfen die Zeit nicht noch einmal einplanen.
        again.checkpoint(at("09:30"));
        again.apply_tickets(logged, at("09:45"));
        assert_eq!(show(&again), "A 08:00-10:00");
    }

    #[test]
    fn bleibt_bei_wiederholten_abgleichen_ohne_aenderung_stabil() {
        let mut state = three();
        let before = show(&state);
        for time in ["08:05", "08:50", "09:59", "10:00", "10:31", "11:15"] {
            state.apply_tickets(state.tickets.clone(), at(time));
        }
        assert_eq!(show(&state), before);
    }

    #[test]
    fn beginnt_am_naechsten_morgen_frisch_und_rechnet_erfasstes_an() {
        let state = setup(vec![ticket("A", 600)], "08:00");
        let logged = edited(&state, "A", |t| t.spent = Some(480));
        let next = after(&state, |s| {
            s.apply_tickets(logged, at("17:30"));
            s.checkpoint(on(11, "07:50"));
        });
        assert_eq!(next, "A 08:00-10:00");
    }
}

mod eigene_eingriffe {
    use super::*;

    fn two() -> PlanState {
        setup(vec![ticket("A", 120), ticket("B", 60)], "07:30")
    }

    #[test]
    fn pinnt_ein_ticket_auf_eine_uhrzeit() {
        let mut state = two();
        state.pin("B", date(THURSDAY), minute("09:00"), at("07:30"), 1);
        assert_eq!(show(&state), "A 08:00-09:00, B 09:00-10:00, A 10:00-11:00");
        state.unpin("B", at("07:30"));
        assert_eq!(show(&state), "A 08:00-10:00, B 10:00-11:00");
    }

    #[test]
    fn unterbricht_das_laufende_ticket() {
        let soon = after(&two(), |s| s.pin("B", date(THURSDAY), minute("08:20"), at("08:22"), 1));
        assert_eq!(soon, "A 08:00-08:20, B 08:20-09:20, A 09:20-11:00");

        let mut later = two();
        later.pin("B", date(THURSDAY), minute("09:00"), at("08:22"), 1);
        assert_eq!(show(&later), "A 08:00-09:00, B 09:00-10:00, A 10:00-11:00");
        later.checkpoint(at("09:30"));
        assert_eq!(show(&later), "A 08:00-09:00, B 09:00-10:00, A 10:00-11:00");
    }

    #[test]
    fn verschiebt_auch_das_laufende_ticket() {
        let moved = after(&two(), |s| s.pin("A", date(THURSDAY), minute("14:00"), at("08:40"), 1));
        assert_eq!(moved, "B 08:40-09:40, A 14:00-16:00");
    }

    #[test]
    fn vergisst_den_pin_wenn_der_tag_vorbei_ist() {
        let mut state = two();
        state.pin("B", date(11), minute("10:00"), at("08:00"), 1);
        assert_eq!(show_day(&build_plan(&state), 1), "B 10:00-11:00");
        state.checkpoint(on(14, "08:00"));
        assert!(state.adjust.pins.is_empty());
    }

    #[test]
    fn beginnt_genau_dort_wo_man_es_hinlegt() {
        let late = after(&two(), |s| s.pin("B", date(THURSDAY), minute("16:45"), at("08:30"), 1));
        assert_eq!(late, "A 08:00-10:00, B 16:45-17:00");
    }

    #[test]
    fn gibt_dem_letzten_griff_vorrang() {
        let stacked = after(&two(), |s| {
            s.pin("A", date(THURSDAY), minute("09:00"), at("07:30"), 1);
            s.pin("B", date(THURSDAY), minute("10:00"), at("07:30"), 2);
        });
        assert_eq!(stacked, "A 09:00-10:00, B 10:00-11:00, A 11:00-12:00");
    }

    #[test]
    fn nimmt_als_naechstes_direkt_nach_dem_laufenden_ticket() {
        let state = setup(vec![ticket("A", 60), ticket("B", 60), ticket("C", 60)], "08:00");
        let next = after(&state, |s| s.move_to_front("C", at("08:20")));
        assert_eq!(next, "A 08:00-09:00, C 09:00-10:00, B 10:00-11:00");
    }

    #[test]
    fn haelt_die_eigene_planzeit_bis_youtrack_neu_schaetzt() {
        let shorter = after(&two(), |s| s.set_planned("A", 60, at("08:20")));
        assert_eq!(shorter, "A 08:00-09:00, B 09:00-10:00");

        let longer = changed(&two(), |s| s.set_planned("A", 180, at("08:20")));
        assert_eq!(show(&longer), "A 08:00-11:00, B 11:00-12:00");
        let tickets = edited(&longer, "A", |t| t.estimate = Some(150));
        assert_eq!(after(&longer, |s| s.apply_tickets(tickets, at("08:20"))), "A 08:00-10:30, B 10:30-11:30");
    }

    #[test]
    fn laesst_neue_feste_zeiten_sofort_gelten() {
        let state = two();
        let mut with_daily = state.settings.clone();
        with_daily.fixed.push(daily("09:30", "09:45"));
        let next = after(&state, |s| s.change_settings(with_daily, at("08:40")));
        assert_eq!(next, "A 08:00-09:30, A 09:45-10:15, B 10:15-11:15");

        let later = Settings { work_start: minute("09:00"), ..state.settings.clone() };
        assert_eq!(after(&state, |s| s.change_settings(later, at("07:30"))), "A 09:00-11:00, B 11:00-12:00");
    }

    #[test]
    fn blendet_tickets_aus() {
        assert_eq!(after(&two(), |s| s.hide("A", at("08:30"))), "B 08:30-09:30");
    }
}
