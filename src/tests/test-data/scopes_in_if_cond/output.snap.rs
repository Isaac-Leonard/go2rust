impl Checker {
    pub fn indexExpr(&mut self, x: &mut operand, e: &mut indexedExpr) -> bool {
        let mut check = self;
        let mut isFuncInst: bool = Default::default();
        if underIs(
            x.typ(),
            |u: Type| -> bool {
                match u {
                    &mut Basic(t) => {
                        if isString(t) {
                            e = universeByte;
                            mode = value;
                        }
                    }
                    &mut Array(t) => {
                        l = t.len;
                        e = t.elem;
                        if x.mode() != variable {
                            mode = value;
                        }
                    }
                    &mut Pointer(t) => {
                        let (mut t, mut __) = t
                            .base
                            .Underlying()
                            .as_type::<&mut Array>();
                        if t != nil {
                            l = t.len;
                            e = t.elem;
                        }
                    }
                    &mut Slice(t) => e = t.elem,
                    &mut Map(t) => {
                        k = t.key;
                        e = t.elem;
                    }
                };
                {}
            },
        ) {
            if key != nil {}
        }
    }
}
