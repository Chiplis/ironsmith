//! Behavioral controls for metadata-only notes. The report keeps these outside
//! the ruling pass rate. A printing joke, for example, has no rules assertion.
use super::*;

pub(super) fn run(c: &Case) {
    let mut g = game();
    for face in &c.faces {
        g.register_linked_face_definition(face);
    }
    let transform = c.scenario == "control:transform";
    let origin = if transform {
        Zone::Battlefield
    } else {
        Zone::Hand
    };
    let first = g.create_object_from_definition(&c.def, A, origin);
    let identity = g.object(first).unwrap().stable_id;
    let front = c.def.card.name.as_str();
    if transform || c.scenario == "control:front" {
        assert_eq!(g.current_name(first).as_deref(), Some(front));
        assert_eq!(c.def.card.other_face, Some(c.faces[1].card.id));
    }
    if transform {
        assert!(g.transform_permanent(first).unwrap());
        assert_eq!(
            g.current_name(first).as_deref(),
            Some(c.faces[1].card.name.as_str())
        );
        assert_eq!(g.object(first).unwrap().stable_id, identity);
    }
    let mut prior = first;
    for zone in [Zone::Exile, Zone::Hand] {
        g.move_object_by_effect(prior, zone).unwrap();
        let next = g.find_object_by_stable_id(identity).unwrap();
        assert_ne!(next, prior);
        let current = g.object(next).unwrap();
        assert_eq!(current.owner, A);
        assert_eq!(current.zone, zone);
        if transform || c.scenario == "control:front" {
            assert_eq!(g.current_name(next).as_deref(), Some(front));
        }
        prior = next;
    }
}
