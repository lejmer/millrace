use millrace_results::{Schema, table};

macro_rules! catalog {
    ($($tag:ident => $table:expr;)+) => {
        #[repr(usize)]
        pub(super) enum Table { $($tag,)+ }

        pub fn schemas()->Vec<Schema>{ vec![$($table,)+] }

        pub fn defaults(plan:&millrace_execution_ir::dynamics::DynamicPlan)->Vec<String>{
            let market=&plan.market;
            [$(Table::$tag,)+].into_iter().zip(schemas()).filter_map(|(tag,s)|{
                let active=match tag {
                    Table::Series=>false,
                    Table::Changes|Table::States|Table::FinalState=>!plan.state.is_empty(),
                    Table::Processes|Table::Flows=>!plan.processes.is_empty(),
                    Table::Mandates|Table::Institutions=>!market.institutions.mandates.is_empty(),
                    Table::Loans|Table::Desks=>!market.institutions.desks.is_empty(),
                    Table::Shops=>!market.institutions.shops.is_empty(),
                    Table::Claims|Table::Contracts=>!plan.claims.is_empty(),
                    Table::Instruments|Table::Marks=>!market.instruments.is_empty(),
                    Table::Transfers|Table::Positions=>!market.positions.is_empty(),
                    Table::Quotes|Table::Conversions=>!market.quotes.is_empty(),
                    Table::Venues|Table::Shortfalls=>!market.venues.is_empty(),
                    Table::Trades|Table::Settlements|Table::Orders|Table::Tickets=>!market.tickets.is_empty(),
                    Table::Solutions=>!market.problems.is_empty(),
                    Table::Balances|Table::Payments|Table::Accounts=>!plan.accounts.is_empty(),
                    _=>true,
                };
                active.then(||s.name.to_owned())
            }).collect()
        }
    };
}

macro_rules! fact {
    ($name:literal,$desc:literal,[$($dep:literal),*],$($fields:tt)+) => {
        table!($name,$desc,[sequence,ordinal],["routes" $(,$dep)*],
            sequence:U64,ordinal:U64,tick:U64,batch:U64,delivery_id:U64,route_id:U64,$($fields)+)
    }
}

catalog! {
    Series => table!("series", "Committed period observations", [request_id, period, ordinal], ["units"],
        request_id: U64, period: U64, ordinal: U64, name: Utf8, arm: Utf8, start_tick: U64, close_tick: U64,
        actor_id: U64 true, member_key: U64 true, frequency: U64 true,
        delivery_id: U64 true, occurrence_id: U64 true, revision: U64 true, occurred_tick: U64 true,
        visible_tick: U64 true, visible_batch: U64 true, precedence: U64 true,
        kind: Utf8, integer: I64 true, denominator: I64 true,
        real: F64 true, boolean: Bool true, unit_id: U64 true, asset_id: U64 true);
    Actors => table!("actors", "Owner identities and optional population keys", [actor_id], [],
        actor_id: U64, identity: U64, name: Utf8, member_key: U64 true);
    Units => table!("units", "Storage units and decimal scales", [unit_id], [], unit_id: U64, name: Utf8,
        scale: U64 true);
    Accounts => table!("accounts", "Account ownership and opening cash", [account_id], ["actors", "units"],
        account_id: U64, actor_id: U64, unit_id: U64, opening_minor: I64, path: Utf8 true);
    Routes => table!("routes", "Typed connections", [route_id], ["actors"], route_id: U64, identity: U64,
        name: Utf8, source_id: U64, recipient_id: U64, event: Utf8);
    Deliveries => table!("deliveries", "Delivered envelopes in availability time", [delivery_id],
        ["routes"], delivery_id: U64, sequence: U64, tick: U64, batch: U64, occurred_tick: U64,
        occurrence_id: U64, revision: U64, route_id: U64, precedence: U64 true);
    Payloads => table!("payloads", "One typed field per delivered envelope", [delivery_id, field_index],
        ["deliveries", "accounts"], delivery_id: U64, field_index: U64, kind: Utf8, integer: I64 true,
        denominator: I64 true, real: F64 true, boolean: Bool true, unit_id: U64 true, asset_id: U64 true);
    Payments => fact!("payments", "Payment attempts including refusals", ["accounts"], from_account: U64,
        to_account: U64, unit_id: U64, amount_minor: I64, accepted: Bool);
    Connections => fact!("messages", "Enqueued, routed and cancelled messages", [], action: Utf8,
        related_id: U64, link_id: U64 true);
    Changes => fact!("state_changes", "Committed replacements", ["states"], state_id: U64, kind: Utf8,
        integer: I64 true, denominator: I64 true, real: F64 true, boolean: Bool true, unit_id: U64 true,
        asset_id: U64 true);
    Observations => fact!("observations", "Recorded checks and publications", ["accounts"], output_id: U64
        true, kind: Utf8, integer: I64 true, denominator: I64 true, real: F64 true, boolean: Bool true,
        unit_id: U64 true, asset_id: U64 true);
    Flows => fact!("process_events", "Crossings and process changes", ["processes"], process_id: U64,
        action: Utf8, value: F64 true);
    Processes => table!("processes", "Continuous coordinate endpoints", [process_id], ["actors"],
        process_id: U64, identity: U64, actor_id: U64, initial: F64, final_value: F64 true);
    Balances => table!("final_balances", "Closing account balances", [account_id], ["accounts"],
        account_id: U64, balance_minor: I64, available_minor: I64 true);
    States => table!("states", "State definitions and initial values", [state_id], ["actors", "accounts"],
        state_id: U64, actor_id: U64, name: Utf8, kind: Utf8, integer: I64 true, denominator: I64 true,
        real: F64 true, boolean: Bool true, unit_id: U64 true, asset_id: U64 true);
    FinalState => table!("final_state", "Last committed state", [state_id], ["states"], state_id: U64,
        kind: Utf8, integer: I64 true, denominator: I64 true, real: F64 true, boolean: Bool true, unit_id:
        U64 true, asset_id: U64 true);
    Instruments => table!("instruments", "Instruments and closing marks", [instrument_id], ["actors",
        "units"], instrument_id: U64, asset_id: U64, issuer_id: U64, unit_id: U64, increment: I64,
        multiplier: I64, opening_mark: I64, closing_mark: I64, supply: I64);
    Positions => table!("positions", "Custody balances", [position_id], ["accounts", "instruments"],
        position_id: U64, instrument_id: U64, account_id: U64, opening: I64, units: I64, offered: I64);
    Venues => table!("venues", "Venue terms", [venue_id], ["instruments", "accounts"], venue_id: U64,
        operator_id: U64, instrument_id: U64, lot: I64, tick_size: I64, fee_account: U64, fee_per_lot: I64,
        collateral_per_lot: I64, settlement_delay: U64, disclosure_delay: U64);
    Tickets => table!("tickets", "Order identities and closing status", [ticket_id], ["positions",
        "venues"], ticket_id: U64, identity: U64, venue_id: U64, position_id: U64, side: Utf8, remaining:
        I64, price_minor: I64, status: Utf8, priority: U64);
    Quotes => table!("quotes", "Conversion terms and validity", [quote_id], ["accounts"], quote_id: U64,
        dealer_id: U64, base_account: U64, terms_account: U64, base_unit: U64, terms_unit: U64, numerator:
        I64, denominator: I64, increment: I64, from_tick: U64, until_tick: U64);
    Claims => table!("claims", "Contract terms and final status", [claim_id], ["accounts"], claim_id: U64,
        identity: U64, from_account: U64, to_account: U64, amount_minor: I64, loan: Bool, posted: Bool,
        balance_minor: I64, phase: Utf8);
    Orders => fact!("orders", "Order operations and refusals", ["tickets"], site: U64, ticket_id: U64,
        operation: Utf8, quantity: I64 true, limit_minor: I64 true, accepted: Bool, refusal: Utf8 true);
    Trades => table!("trades", "Trades at the exported cut", [trade_id], ["tickets"], trade_id: U64,
        venue_id: U64, buy_ticket: U64, sell_ticket: U64, quantity: I64, price_minor: I64, amount_minor:
        I64, fee_minor: I64, collateral_minor: I64, filled_tick: U64, filled_batch: U64, due_tick: U64,
        due_batch: U64, settled_tick: U64 true, settled_batch: U64 true);
    Settlements => fact!("trade_events", "Fills, deferrals and settlements", ["trades"], site: U64,
        trade_id: U64, action: Utf8);
    Shortfalls => fact!("shortfalls", "Unfunded settlements", ["venues"], site: U64, venue_id: U64,
        account_id: U64, missing_minor: I64);
    Transfers => fact!("inventory", "Supply and position movements", ["positions"], site: U64,
        from_position: U64 true, to_position: U64, quantity: I64, accepted: Bool);
    Marks => fact!("marks", "Price changes", ["instruments"], site: U64, instrument_id: U64, price_minor:
        I64);
    Mandates => table!("mandates", "Delegated participants at cut", [mandate_id], ["accounts"],
        mandate_id: U64, account_id: U64, generation: I64, active: Bool);
    Desks => table!("credit_desks", "Credit facilities at cut", [desk_id], ["mandates"], desk_id: U64,
        lender_account: U64, borrower_mandate: U64, ceiling_minor: I64, issued: I64, outstanding_minor: I64);
    Loans => table!("open_loans", "Outstanding claims in origination order", [desk_id, serial], ["credit_desks"],
        desk_id: U64, serial: I64, generation: I64, principal_minor: I64, defaulted: Bool);
    Shops => table!("workshops", "Production and consumption at cut", [shop_id], ["mandates", "positions"],
        shop_id: U64, producer_mandate: U64, worker_account: U64, position_id: U64, shifts: U64, sold: I64);
    Institutions => fact!("institutional_events", "Service decisions in commit order", ["mandates"],
        site: U64, operation: Utf8, service_id: U64, generation: I64, serial: I64 true, amount_minor: I64,
        quantity: I64, accepted: Bool);
    Contracts => fact!("contracts", "Loan actions", ["claims"], site: U64, claim_id: U64, operation: Utf8,
        basis_points: U64 true, accepted: Bool, balance_minor: I64);
    Conversions => fact!("conversions", "Currency conversions", ["quotes"], site: U64, quote_id: U64,
        amount_minor: I64, received_minor: I64 true);
    Solutions => table!("solutions", "Auction solution coordinates", [sequence, ordinal, coordinate],
        ["routes"], sequence: U64, ordinal: U64, tick: U64, batch: U64, delivery_id: U64, route_id: U64,
        site: U64, problem_id: U64, coordinate: U64, value: I64, visited: U64, fallback: Bool);
}
