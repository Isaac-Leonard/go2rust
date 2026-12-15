fn test(){
let mut arr = {
let array: [AnonymousStruct1; 2] = [AnonymousStruct1 {
test: true,
}, AnonymousStruct1 {
test: false,
}];
array
}.as_slice();
}