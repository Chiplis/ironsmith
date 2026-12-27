use ironsmith_core::{FrozenNumericParameter,CreationNumericProperty};
#[test]
fn fixed_parameter_preserves_numeric_wire_compatibility(){assert_eq!(serde_json::to_string(&FrozenNumericParameter::Fixed(4)).unwrap(),"4");assert_eq!(serde_json::from_str::<FrozenNumericParameter>("4").unwrap(),FrozenNumericParameter::Fixed(4));assert_eq!(FrozenNumericParameter::Creation(CreationNumericProperty::ManaValue).fixed(),None);}
