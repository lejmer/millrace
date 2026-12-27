//! Only requested catalogues are parsed. Immutable bundles are shared across clients and threads.
use std::sync::OnceLock;

use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use unic_langid::LanguageIdentifier;

type Bundle = FluentBundle<FluentResource>;

struct Catalogue {
    tag: &'static str,
    source: &'static str,
    bundle: OnceLock<Bundle>,
}

impl Catalogue {
    const fn new(tag: &'static str, source: &'static str) -> Self {
        Self { tag, source, bundle: OnceLock::new() }
    }

    fn bundle(&self) -> &Bundle {
        self.bundle.get_or_init(|| {
            let language: LanguageIdentifier = self.tag.parse().expect("validated language tag");
            let mut bundle = Bundle::new_concurrent(vec![language]);
            let resource = FluentResource::try_new(self.source.to_owned()).expect("validated Fluent source");

            bundle.add_resource(resource).expect("unique message keys");

            bundle
        })
    }
}

// One generated variant per message. A missing key or renamed argument breaks the
// Rust call site at compile time. Translators can reorder arguments freely.
macro_rules! messages {
    ($($name:ident $id:literal $({ $($arg:ident),+ })?,)*) => {
        pub(crate) enum Message<'a> {
            $($name $({ $($arg: &'a str),+ })?,)*
        }

        impl Locale {
            pub(crate) fn text(self, message: Message<'_>) -> String {
                let (key, args) = match message {
                    $(Message::$name $({ $($arg),+ })? => {
                        let args = FluentArgs::new();
                        $(let args = {
                            let mut args = args;
                            $(args.set(stringify!($arg), $arg);)+
                            args
                        };)?

                        ($id, args)
                    },)*
                };

                self.format(key, &args)
            }
        }
    };
}

include!(concat!(env!("OUT_DIR"), "/catalogues.rs"));

#[derive(Clone, Copy)]
pub struct Locale(&'static Catalogue);

impl Default for Locale {
    fn default() -> Self {
        Self(CATALOGUES.iter().find(|c| c.tag == "en").expect("English catalogue"))
    }
}

impl Locale {
    /// Accept editor language tags and OS locale names such as sv_SE.UTF-8.
    pub fn select(tag: &str) -> Self {
        let tag = tag.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
        let mut candidate = tag.as_str();

        loop {
            if let Some(catalogue) = CATALOGUES.iter().find(|c| c.tag.eq_ignore_ascii_case(candidate)) {
                return Self(catalogue);
            }

            let Some((parent, _)) = candidate.rsplit_once('-') else {
                return Self::default();
            };

            candidate = parent;
        }
    }

    /// Localise static presentation keys once per requesting client.
    pub fn client_labels(self) -> std::collections::BTreeMap<&'static str, String> {
        let args = FluentArgs::new();

        CLIENT_KEYS.iter().map(|&key| (key, self.format(key, &args))).collect()
    }

    pub fn tag(self) -> &'static str {
        self.0.tag
    }

    fn format(self, key: &str, args: &FluentArgs<'_>) -> String {
        let bundle = self.0.bundle();

        let Some(pattern) = bundle.get_message(key).and_then(|message| message.value()) else {
            // The generated message enum guarantees a complete English catalogue.
            assert_ne!(self.tag(), "en", "missing English message {key}");

            let parent = self
                .tag()
                .rsplit_once('-')
                .map_or_else(Self::default, |(base, _)| Self::select(base));

            return parent.format(key, args);
        };

        let mut errors = Vec::new();
        let result = bundle.format_pattern(pattern, Some(args), &mut errors);

        assert!(errors.is_empty(), "invalid Fluent arguments for {key}: {errors:?}");

        result.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{CATALOGUES, Catalogue, Locale, Message};

    #[test]
    fn regional_overrides_fall_back_per_key() {
        static REGIONAL: Catalogue = Catalogue::new("sv-FI", "unknown = Lokal översättning\n");

        let locale = Locale(&REGIONAL);

        assert_eq!(locale.text(Message::Unknown), "Lokal översättning");
        assert_eq!(locale.text(Message::ExpectedInteger), "Förväntade ett heltal");
    }

    #[test]
    fn every_embedded_bundle_loads_and_is_reused() {
        for catalogue in &CATALOGUES {
            let locale = Locale::select(catalogue.tag);

            assert_eq!(locale.tag(), catalogue.tag);
            assert!(std::ptr::eq(locale.0.bundle(), catalogue.bundle()));
        }
    }
}
