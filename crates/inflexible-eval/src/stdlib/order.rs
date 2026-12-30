//! `order`: the `Order` type returned by every `compare` and used by `list::sort` (SPEC 13.2).
//!
//! Values are built with [`Value::order`](crate::value::Value::order).

use crate::native::{NativeModule, NativeType};

pub static MODULE: NativeModule = NativeModule {
    name: "order",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: "Order",
        constructors: &[("Less", &[]), ("Equal", &[]), ("Greater", &[])],
    }],
    tests_only: false,
};

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::value::Value;

    #[test]
    fn constructors_match_value_order() {
        let [order] = MODULE.types else {
            panic!("one type")
        };
        for (ordering, (constructor, fields)) in
            [Ordering::Less, Ordering::Equal, Ordering::Greater]
                .into_iter()
                .zip(order.constructors)
        {
            let value = Value::order(ordering);
            let data = value.as_data().expect("data");
            assert_eq!(&*data.type_name, order.name);
            assert_eq!(&*data.constructor, *constructor);
            assert!(fields.is_empty());
            assert_eq!(value.as_order(), Ok(ordering));
        }
    }
}
