use super::{select_pin, FleetSelection};
use std::sync::{Arc, Mutex};
use tracing::{field::Field, span, Event, Level, Metadata, Subscriber};

#[derive(Default)]
struct Warnings(Mutex<Vec<String>>);

impl Subscriber for Warnings {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        assert!(event.is_root());
        assert_eq!(event.metadata().level(), &Level::WARN);
        assert_eq!(event.metadata().fields().len(), 1);
        event.record(&mut |field: &Field, value: &dyn std::fmt::Debug| {
            assert_eq!(field.name(), "message");
            self.0.lock().unwrap().push(format!("{value:?}"));
        });
    }
}

#[test]
fn only_missing_and_conflicting_pins_emit_warnings() {
    let warnings = Arc::new(Warnings::default());
    tracing::subscriber::with_default(Arc::clone(&warnings), || {
        assert!(
            matches!(select_pin(vec!["a".into()]), FleetSelection::Selected(pin) if pin == "a")
        );
        assert!(warnings.0.lock().unwrap().is_empty());
        assert!(matches!(select_pin(vec![]), FleetSelection::Missing));
        assert_eq!(*warnings.0.lock().unwrap(), ["no fleet release pin"]);
        assert!(matches!(
            select_pin(vec!["a".into(), "b".into()]),
            FleetSelection::Conflict
        ));
        assert_eq!(
            *warnings.0.lock().unwrap(),
            ["no fleet release pin", "conflicting fleet release pins"]
        );
    });
}
