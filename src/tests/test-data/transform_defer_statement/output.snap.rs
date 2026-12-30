fn test() {
    let _defer = core::mem::DropGuard::new((), || x());
}
