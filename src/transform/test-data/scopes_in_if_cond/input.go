package test

func (check *Checker) indexExpr(x *operand, e *indexedExpr) (isFuncInst bool) {
	if underIs(x.typ(), func(u Type) bool {
		switch t := u.(type) {
		case *Basic:
			if isString(t) {
				e = universeByte
				mode = value
			}
		case *Array:
			l = t.len
			e = t.elem
			if x.mode() != variable {
				mode = value
			}
		case *Pointer:
			if t, _ := t.base.Underlying().(*Array); t != nil {
				l = t.len
				e = t.elem
			}
		case *Slice:
			e = t.elem
		case *Map:
			k = t.key
			e = t.elem
		}
	}) {
		if key != nil {
		}
	}
}
