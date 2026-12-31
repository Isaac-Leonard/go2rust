#[derive(Default)]
pub struct AnonymousStruct1 {
    pub operations: Box<dyn Fn(&mut File)>,
}
static mut modifyEmptyFilesTests: AnonymousStruct1 = AnonymousStruct1 {
    ..Default::default()
};
