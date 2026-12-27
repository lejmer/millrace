use millrace_execution_ir::market::MarketPlan;
use millrace_model_ir::market::MarketIr;
use millrace_symbols::market::Side;

pub(super) fn lower_market(m: MarketIr) -> MarketPlan {
    let mut auctions = vec![None; m.problems.len()];
    let mut offsets = vec![0; 2 * m.venues.len() + 1];

    for (i, v) in m.venues.iter().enumerate() {
        if let Some(problem) = v.auction {
            auctions[problem as usize] = Some(i as u32);
        }
    }

    for t in &m.tickets {
        offsets[2 * t.venue as usize + usize::from(t.side == Side::Sell) + 1] += 1;
    }

    for i in 1..offsets.len() {
        offsets[i] += offsets[i - 1];
    }

    let mut books = vec![
        None;
        if m.institutions.books.is_empty() {
            0
        } else {
            m.venues.len()
        }
    ];

    for (i, b) in m.institutions.books.iter().enumerate() {
        books[b.venue as usize] = Some(i as u32);
    }

    MarketPlan {
        books: books.into(),
        institutions: m.institutions,
        grants: m.provider.map_or_else(Box::default, |p| p.issues.into()),
        instruments: m.instruments.into(),
        positions: m.positions.into(),
        quotes: m.quotes.into(),
        venues: m.venues.into(),
        tickets: m.tickets.into(),
        problems: m.problems.into(),
        auctions: auctions.into(),
        offsets: offsets.into(),
    }
}
