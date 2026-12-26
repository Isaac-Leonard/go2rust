fn test(){
pub struct AnonymousStruct1{
pub test: bool,
}
let mut arr = &[AnonymousStruct1 {
test: true,
}, AnonymousStruct1 {
test: false,
}];
}