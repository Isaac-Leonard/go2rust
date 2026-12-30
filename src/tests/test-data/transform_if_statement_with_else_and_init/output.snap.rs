fn test() {
    {
        let (mut a, mut b) = calc();
        if a > b { do_thing() } else { do_other_thing() }
    }
}
