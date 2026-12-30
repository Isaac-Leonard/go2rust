#[derive(Default)]
struct testCase<'a> {
    pub checks: &'a [check],
}
static mut cases: &[testCase] = &[testCase { ..Default::default() }];
