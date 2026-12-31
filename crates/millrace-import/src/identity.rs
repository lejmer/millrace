use crate::Error;
use millrace_base::Cancellation;
use millrace_data::Registry;
use millrace_symbols::Encoding;
use std::sync::Arc;

/// One provider can use multiple aliases for the same member. The registry
/// is shared and the provider's encoding is pinned with the projection.
pub struct Crosswalk {
    pub(crate) registry: Arc<Registry>,
    pub(crate) encoding: Encoding,
}

impl Crosswalk {
    pub fn new(
        registry: Arc<Registry>,
        encoding: Encoding,
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        stop.check()?;

        let validate = |i: usize, local: usize| {
            if i >= limit {
                return Err(Error::Budget);
            }

            if i.is_multiple_of(4096) {
                stop.check()?;
            }

            registry.stable(local).ok_or(Error::Schema)?;

            Ok(())
        };

        match &encoding {
            Encoding::Integer(codes) => {
                for (i, &local) in codes.values().enumerate() {
                    validate(i, local)?;
                }
            }
            Encoding::Text(codes) => {
                for (i, (name, &local)) in codes.iter().enumerate() {
                    if name.is_empty() {
                        return Err(Error::Schema);
                    }

                    validate(i, local)?;
                }
            }
        }

        Ok(Self { registry, encoding })
    }
}
