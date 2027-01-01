// stdin: profile<TAB>line ; stdout: class<TAB>profile<TAB>line<TAB>reason
use std::io::BufRead;
fn main() {
    let (registry, errors) = nocturne_drivers::profile::Registry::builtin();
    for e in &errors { eprintln!("{e:?}"); }
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let Some((id, text)) = line.split_once('\t') else { continue };
        let Some(p) = registry.get(id) else { println!("?\t{id}\t{text}\tno profile"); continue };
        let v = p.policy().classify(text);
        println!("{:?}\t{id}\t{text}\t{}", v.class, v.reason);
    }
}
