type appendSliceWriter<'a> = &'a [byte];
impl <'a>appendSliceWriter<'a> {
pub fn Write(w:&mut Self, p: &[byte])->(int, error){
*w = append(*w, p);
return (len(p), nil);
}
}