type appendSliceWriter<'a> = &'a [byte];
impl <'a>appendSliceWriter<'a> {
// Write writes to the buffer to satisfy [io.Writer].
pub fn Write(&mut self, p: &[byte])->(int, error){let mut w = self;
*w = append(*w, p);
return (len(p), nil);
}
}