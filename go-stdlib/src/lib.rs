#![allow(non_camel_case_types)]
#![allow(clippy::len_without_is_empty)]

pub type string = String;
pub type int = isize;
pub type int8 = i8;
pub type int16 = i16;
pub type int32 = i32;
pub type int64 = i64;
pub type uint = usize;
pub type byte = u8;
pub type uint8 = u8;
pub type uint16 = u16;
pub type uint32 = u32;
pub type uint64 = u64;

pub type map<K, V> = std::collections::HashMap<K, V>;

pub fn len<T: Length>(item: T) -> isize {
    item.len()
}

pub trait Length {
    fn len(&self) -> isize;
}

impl Length for String {
    fn len(&self) -> isize {
        String::len(self) as isize
    }
}

impl Length for &str {
    fn len(&self) -> isize {
        str::len(self) as isize
    }
}

impl<T> Length for &[T] {
    fn len(&self) -> isize {
        <[T]>::len(self) as isize
    }
}

impl<T> Length for Vec<T> {
    fn len(&self) -> isize {
        Vec::len(self) as isize
    }
}

impl<K, V> Length for map<K, V> {
    fn len(&self) -> isize {
        map::len(self) as isize
    }
}

impl<T: Length> Length for &T {
    fn len(&self) -> isize {
        (**self).len()
    }
}

pub trait Clear {
    fn clear(&mut self);
}

pub fn clear<T: Clear>(item: &mut T) {
    item.clear()
}

impl<T> Clear for Vec<T> {
    fn clear(&mut self) {
        Vec::clear(self)
    }
}

impl<K, V> Clear for map<K, V> {
    fn clear(&mut self) {
        map::clear(self)
    }
}

#[macro_export]
macro_rules! map {
	// I'd much rather use `expr` here instead of `tt` but `expr` cannot be followed by a colon.
    ($($key:tt: $val:tt), *) => (
		{
			let mut map=map::new();
			$(map.insert($key, $val);
			)*
				map
		}
	)
}

#[cfg(test)]
pub mod test {
    use std::collections::HashMap;

    use crate::{len, map};

    #[test]
    fn len_can_take_the_right_types() {
        len("hello");
        len(&"hello");
        len(&&"hello");
        len("hello".to_string());
        len(&"hello".to_string());
        len(&&"hello".to_string());
        len(vec![0]);
        len(&vec![0]);
        len(&&vec![0]);
        len([0].as_slice());
        len(&[0].as_slice());
        len(&&&[0].as_slice());
    }

    #[test]
    fn map_works() {
        let mut test_map = HashMap::new();
        test_map.insert("key", 42);
        let map = map! {"key": 42};

        assert_eq!(map, test_map)
    }
}
