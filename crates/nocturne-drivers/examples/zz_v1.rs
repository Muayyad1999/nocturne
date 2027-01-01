//! stdin: JSON array of [profile, line]; stdout: one JSON per line [class, reason]
use std::io::Read;
fn main() {
    let (reg, _) = nocturne_drivers::profile::Registry::builtin();
    let mut t = String::new();
    std::io::stdin().read_to_string(&mut t).unwrap();
    let v: Vec<(String, String)> = serde_json::from_str(&t).unwrap();
    for (p, l) in v {
        let c = reg.get(&p).unwrap().policy().classify(&l);
        println!("{}", serde_json::to_string(&(format!("{:?}", c.class), c.reason)).unwrap());
    }
}
