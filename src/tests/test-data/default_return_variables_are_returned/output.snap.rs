fn test() -> (string, int) {
    let mut hello: string = Default::default();
    let mut world: int = Default::default();
    hello = "The answer is: ".to_string();
    world = 42;
    return (hello, world);
}
