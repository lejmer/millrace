use super::{Call, Checked, E, Scope, Value, deployment, error};
use crate::dynamics::services::{Asset, Command, Credit, Exchange, Holding, Metric, Operation, Services, Shop};

impl Scope<'_> {
    fn asset(&self, value: Value<'_>) -> Checked<String> {
        let unit = deployment::unit(self.index, self.module, &value.path()?, value.0, "std.finance.Instrument")?;

        Ok(unit.identity.to_string())
    }

    /// Map only declared scalar service terms to the paired runner's
    /// existing intervention addresses. Currency terms retain their scale.
    fn term(&mut self, table: &str, name: &str, field: &str, scale: u8) {
        self.paths.insert(
            format!("{name}.{field}"),
            (format!("/economy/services/{table}/{name}/{field}"), scale),
        );
    }

    pub(super) fn install(&mut self, services: &mut Services, name: String, call: &mut Call<'_>) -> Checked<()> {
        let scale = self.currency.scale;

        match call.name {
            "Asset" => {
                let key = deployment::unit(self.index, self.module, &name, call.site, "std.finance.Instrument")?
                    .identity
                    .to_string();

                let asset = Asset {
                    issuer: call.take("issuer")?.path()?,
                    currency: self.currency.identity.to_string(),
                    mark: call.take("mark")?.number(scale)?,
                };

                if services.assets.insert(key.clone(), asset).is_some() {
                    return Err(error(call.site, E::Duplicate));
                }

                self.paths
                    .insert(format!("{name}.mark"), (format!("/economy/services/assets/{key}/mark"), scale));
            }
            "Position" => {
                let holding = Holding {
                    account: call.take("account")?.path()?,
                    asset: self.asset(call.take("asset")?)?,
                    opening: call.take("opening")?.integer()?,
                    book: call.optional("book").map(Value::path).transpose()?,
                };

                self.term("custody", &name, "opening", 0);
                services.custody.insert(name, holding);
            }
            "OrderBook" => {
                let mut book = Exchange {
                    operator: call.take("operator")?.path()?,
                    asset: self.asset(call.take("asset")?)?,
                    lottery: call.take("lottery")?.integer()?,
                    sessions: self.calendar.sessions(call)?,
                    settlement_delay: self.calendar.duration(call.take("settlement")?)?,
                    tape: Default::default(),
                };

                if let Some(tape) = call.optional("tape") {
                    book.tape.insert(tape.path()?, self.calendar.duration(call.take("latency")?)?);
                }

                services.books.insert(name, book);
            }
            "CreditLine" => {
                let desk = Credit {
                    lender: call.take("lender")?.path()?,
                    borrower: call.take("borrower")?.path()?,
                    ceiling: call.take("ceiling")?.number(scale)?,
                    capacity: call.optional("capacity").map(Value::integer).transpose()?.unwrap_or(1),
                };

                self.term("desks", &name, "ceiling", scale);
                self.term("desks", &name, "capacity", 0);
                services.desks.insert(name, desk);
            }
            "Workshop" => {
                let shop = Shop {
                    position: call.take("position")?.path()?,
                    worker: call.take("worker")?.path()?,
                    wage: call.take("wage")?.number(scale)?,
                    product: call.take("product")?.integer()?,
                    price: call.take("price")?.number(scale)?,
                    period: self.calendar.duration(call.take("period")?)?,
                };

                self.term("shops", &name, "price", scale);
                self.term("shops", &name, "wage", scale);
                self.term("shops", &name, "product", 0);
                services.shops.insert(name, shop);
            }
            "Handler" => {
                services
                    .commands
                    .insert(name, Command { operation: Operation::Handler, rank: 0 });
            }
            _ => {
                let op = match call.name {
                    "Borrow" => Operation::Borrow,
                    "RepayAvailable" => Operation::RepayAvailable,
                    "Refinance" => Operation::Refinance,
                    "Default" => Operation::Default,
                    "Recover" => Operation::Recover,
                    "WriteOff" => Operation::WriteOff,
                    "Hire" => Operation::Hire,
                    "Purchase" => Operation::Purchase,
                    "ReplacePair" => Operation::ReplacePair,
                    "Ioc" => Operation::Ioc,
                    _ => return Err(error(call.site, E::Unknown)),
                };

                let operation = op(call.take("")?.path()?);
                let rank = call.optional("rank").map(Value::integer).transpose()?.unwrap_or(0);

                services.commands.insert(name, Command { operation, rank });
            }
        }

        Ok(())
    }
}

pub(super) fn metric(value: Value<'_>) -> Checked<Metric> {
    let mut call = value.call()?;
    let key = call.take("")?.path()?;

    let result = match call.name {
        "Balance" => Metric::Balance(key),
        "Paid" => Metric::Paid(key),
        "Position" => Metric::Position(key),
        "Principal" => Metric::Principal(key),
        "Traffic" => Metric::Traffic(key),
        "Accepted" => Metric::Accepted(key),
        "Rejected" => Metric::Rejected(key),
        "Quantity" => Metric::Quantity(key),
        "Amount" => Metric::Amount(key),
        "Traded" => Metric::Traded(key),
        "LastPrice" => Metric::LastPrice(key),
        _ => return Err(error(call.site, E::Unknown)),
    };

    call.finish()?;

    Ok(result)
}
