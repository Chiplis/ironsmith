//! Copy-on-write sharing for large game-state parts without interior
//! mutability: a clone shares the part; the first write through `DerefMut`
//! copies it (`Arc::make_mut`).
use std::sync::Arc;

#[derive(Default)]
pub struct CowArc<T: Clone>(Arc<T>);

impl<T: Clone> CowArc<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(value))
    }

    pub fn make_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }

    #[inline]
    pub fn as_ptr(&self) -> *const T {
        Arc::as_ptr(&self.0)
    }

    #[inline]
    pub fn downgrade(&self) -> std::sync::Weak<T> {
        Arc::downgrade(&self.0)
    }
}

impl<T: Clone> Clone for CowArc<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: Clone> std::ops::Deref for CowArc<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for CowArc<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

impl<T: Clone + std::fmt::Debug> std::fmt::Debug for CowArc<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.as_ref().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::CowArc;

    #[test]
    fn make_mut_detaches_shared_value_and_downgrade_tracks_allocation() {
        let mut a = CowArc::new(vec![1_u32, 2, 3]);
        let b = a.clone();
        assert!(std::ptr::eq(a.as_ptr(), b.as_ptr()));

        let weak_original = a.downgrade();
        assert_eq!(weak_original.upgrade().as_deref(), Some(&vec![1, 2, 3]));

        let old_ptr = a.as_ptr();
        a.make_mut().push(4);
        assert!(!std::ptr::eq(old_ptr, a.as_ptr()));
        assert!(std::ptr::eq(old_ptr, b.as_ptr()));
        assert_eq!(&*a, &vec![1, 2, 3, 4]);
        assert_eq!(&*b, &vec![1, 2, 3]);
        assert_eq!(weak_original.upgrade().as_deref(), Some(&vec![1, 2, 3]));

        let sole_ptr = a.as_ptr();
        a.make_mut().push(5);
        assert!(std::ptr::eq(sole_ptr, a.as_ptr()));
        assert_eq!(&*a, &vec![1, 2, 3, 4, 5]);

        drop(b);
        assert!(weak_original.upgrade().is_none());
    }
}
