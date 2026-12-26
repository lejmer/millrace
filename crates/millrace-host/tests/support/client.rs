use millrace::dynamics::{Delivery, EffectIr, ReadIr, RouteIr, ScenarioIr, Time};
use millrace_frontend::dynamics::Job;
use millrace_host::Host;
use serde_json::{Value, json};

pub struct Client {
    host: Host,
    envelope: Value,
}

impl Client {
    pub fn open() -> Self {
        let (host, mut envelope) = Host::open(None, 64 << 20, 256).unwrap();

        let auth = envelope.as_object_mut().unwrap();

        auth.remove("actor");
        auth.remove("target");

        Self { host, envelope }
    }

    pub fn send(&mut self, command: Value) -> Result<Value, Value> {
        self.envelope["command"] = command;

        let response = self.host.request(&serde_json::to_vec(&self.envelope).unwrap());
        let mut object = response;

        if object.get("error").is_some() {
            Err(object["error"].take())
        } else {
            Ok(object["ok"].take())
        }
    }
}

pub fn build(n: u64) -> Value {
    let job = Job {
        scenario: ScenarioIr {
            actors: vec!["Venue".into()],
            revision: 1,
            ticks_per_second: 1,
            batch_limit: 16,
            work_limit: 4 * n,
            routes: vec![RouteIr {
                name: "Signal".into(),
                source: 0,
                recipient: 0,
                event: "Signal".into(),
                fields: vec![],
                validity: None,
                ordered: false,
                call: None,
                actions: vec![EffectIr::Record(ReadIr::Present(0)).into()],
            }],
            events: (0..n)
                .map(|id| Delivery {
                    id,
                    occurrence: id,
                    revision: 0,
                    route: 0,
                    occurred: id,
                    at: Time::new(id, 0),
                    precedence: None,
                    fields: Default::default(),
                })
                .collect(),
            ..Default::default()
        },
        ..Default::default()
    };

    json!({"op":"build","base":0,"files":[{"uri":"bench.mr","text":"module bench;"}],"manifest":job})
}
