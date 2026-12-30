fn test() {
    select! {
        res1 = chan1.recv() => { dothing() } res2 = chan2.recv() => { do_other_thing() }
    }
}
