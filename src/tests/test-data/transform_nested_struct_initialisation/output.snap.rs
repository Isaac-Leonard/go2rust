#[derive(Default)]
struct inner {
    pub inner_key: string,
}
#[derive(Default)]
struct outter {
    pub outter_key: inner,
}
fn test() {
    let mut test = outter {
        outter_key: inner {
            inner_key: "hello".to_string(),
        },
    };
}
