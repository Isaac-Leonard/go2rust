#[derive(Default)]
pub struct AnonymousStruct1 {
    pub operations: Box<dyn Fn(&mut File)>,
}
#[derive(Default)]
pub struct AnonymousStruct2 {
    pub operations: Box<dyn Fn(&mut File)>,
}
static mut modifyEmptyFilesTests: AnonymousStruct1 = AnonymousStruct2 {};
