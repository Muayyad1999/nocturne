//! The words of people's lists: what a heading is about, what a kind of place
//! or a kind of thing is called, in the languages such lists are written in.
//!
//! Every word is folded ([`crate::ident::fold`]): small, without accents,
//! without spaces. A word that is missing here is no error, only a column a
//! person has to name once.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::ident::fold;
use crate::model::{GearKind, PlaceKind};

/// What one word of a heading is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sense {
    // --- things
    Name,
    Alias,
    Old,
    Short,
    Thing(GearKind),
    /// "Device", "box": a thing, and no word of what sort.
    AnyThing,
    Kind,
    Managed,
    Model,
    Maker,
    Serial,
    Asset,
    Code,
    Mac,
    Ip,
    Address,
    Use,
    Owner,
    Bought,
    Warranty,
    Date,
    Notes,
    // --- places
    Place(PlaceKind),
    /// "Location": a place, and no word of what sort.
    AnyPlace,
    Spot,
    Unit,
    Height,
    Depth,
    Form,
    // --- ports and power
    Port,
    /// More than one of them, which mostly means how many.
    Ports,
    Count,
    Poe,
    Copper,
    Sfp,
    Watt,
    Label,
    Vlan,
    Sits,
    Mark,
    // --- cables
    Uplink,
    Own,
    From,
    To,
    Panel,
    Jack,
    Cable,
    Colour,
    Length,
    // --- people
    Person,
    Key,
    Holder,
    Hours,
    Phone,
    // --- neither
    Login,
    /// A number, an id: of what the other words say.
    Number,
    /// Counts the rows and says nothing.
    Running,
    /// "Floors": how many a building has, and none of them by name.
    HowMany,
    /// Known, and of no use here: a mail address, a price.
    Other,
}

use GearKind as G;
use PlaceKind as P;
use Sense::*;

/// Words of languages that put what it is about at the end: *main building*.
const AT_THE_END: &[(Sense, &str)] = &[
    (
        Name,
        "name names namen noms nombres hostname host sysname fqdn bezeichnung designation title geratename \
         devicename",
    ),
    (Alias, "alias aliases aka nickname alsoknownas spitzname"),
    (Old, "old former previous alt alter alte altername vorher"),
    (
        Short,
        "short shortname abbreviation abbr abbrev acronym kurzel abk abkurzung kurzname",
    ),
    (Thing(G::Switch), "switch switches sw poeswitch"),
    (Thing(G::Router), "router routers"),
    (Thing(G::Firewall), "firewall firewalls"),
    (
        Thing(G::Camera),
        "camera cameras cam cams cctv ipcamera ipcam kamera kameras",
    ),
    (
        Thing(G::AccessPoint),
        "accesspoint accesspoints ap aps wap wlanap wifiap",
    ),
    (Thing(G::Recorder), "recorder nvr dvr rekorder"),
    (Thing(G::Ups), "ups usv"),
    (Thing(G::Printer), "printer printers drucker"),
    (Thing(G::Phone), "ipphone ipphones handset"),
    (Thing(G::Server), "server servers"),
    (
        AnyThing,
        "device devices equipment box boxes gerat gerate geraet geraete node component \
         komponente hardware gear thing item",
    ),
    (
        Kind,
        "type types typ kind art category kategorie class devicetype geratetyp",
    ),
    (Managed, "managed manageable verwaltet managebar"),
    (
        Model,
        "model modell product produkt partnumber partno pn sku platform ordernumber \
         artikel artikelnummer bestellnummer",
    ),
    (
        Maker,
        "maker manufacturer vendor brand make hersteller marke mfr mfg fabrikat \
         lieferant",
    ),
    (
        Serial,
        "serial serials sn serialnumber serialno serialnr seriennummer seriennr serien \
         sernr servicetag fabrikationsnummer",
    ),
    (
        Asset,
        "asset assettag assetnumber assetno assetid inventarnummer inventarnr inventar \
         inventory inventorynumber inventoryno inv invno invnr anlagennummer anlagennr \
         propertytag",
    ),
    (Code, "code barcode qr qrcode"),
    (
        Mac,
        "mac macs macaddress macaddr macadresse hwaddr hwaddress hardwareaddress \
         physicaladdress ethernetaddress physikalischeadresse",
    ),
    (
        Ip,
        "ip ips ipaddress ipaddr ipadresse ipv4 ipv6 mgmtip managementip mgmt \
         management",
    ),
    (Address, "address adresse addr anschrift street strasse"),
    (
        Use,
        "use usedfor purpose usage function zweck verwendung verwendungszweck nutzung \
         funktion role rolle application service",
    ),
    (
        Owner,
        "owner ownedby belongs belongsto eigentumer besitzer gehort eigentum \
         responsibility department abteilung",
    ),
    (
        Bought,
        "bought purchased purchase purchasedate dateofpurchase gekauft kaufdatum kauf \
         anschaffung anschaffungsdatum installed installdate installation \
         installationdate inbetriebnahme installiert einbaudatum",
    ),
    (
        Warranty,
        "warranty warrantyuntil warrantyend guarantee garantie garantiebis \
         gewahrleistung",
    ),
    (Date, "date datum year jahr"),
    (
        Notes,
        "note notes remark remarks comment comments info information details \
         description descr desc bemerkung bemerkungen anmerkung anmerkungen notiz \
         notizen kommentar kommentare beschreibung hinweis hinweise sonstiges misc \
         other observations",
    ),
    (
        Place(P::Site),
        "site sites campus branch standort standorte property liegenschaft city town \
         stadt ort",
    ),
    (
        Place(P::Building),
        "building buildings bldg bld blg build gebaude gebaeude geb haus house block \
         objekt tower hall halle",
    ),
    (
        Place(P::Floor),
        "floor flr fl level storey story etage stockwerk stock geschoss geschoß ebene",
    ),
    (
        Place(P::Room),
        "room rooms rm raum raume zimmer office buro buero zi",
    ),
    (
        Place(P::Closet),
        "closet closets idf mdf commsroom telecomroom networkroom serverroom serverraum \
         wiringcloset verteiler verteilerraum verteilerschrank edv edvraum technikraum \
         netzwerkraum unterverteilung uv",
    ),
    (
        Place(P::Rack),
        "rack racks cabinet cabinets cab schrank netzwerkschrank serverschrank \
         enclosure",
    ),
    (
        Place(P::Area),
        "area zone wing bereich trakt flugel section abschnitt",
    ),
    (
        AnyPlace,
        "location locations loc place where whereitis installedat installedin lage \
         aufstellort einbauort wo installationsort verortung path",
    ),
    (
        Spot,
        "spot position pos exactly placement mountedat mounting montageort montage \
         whereexactly wogenau locationdetail locationdetails",
    ),
    (
        Unit,
        "unit units u ru rackunit rackunits uposition he hoheneinheit hoheneinheiten \
         startu slot",
    ),
    (
        Height,
        "height hohe hoehe size grosse sizeu heightu uheight",
    ),
    (Depth, "depth tiefe"),
    (Form, "form bauform mounttype racktype bauart"),
    (
        Port,
        "port interface intf iface anschluss schnittstelle plug",
    ),
    (
        Ports,
        "ports interfaces anschlusse portcount portanzahl portzahl",
    ),
    (
        Count,
        "count qty quantity anzahl numberof noof nrof amount howmany menge stuckzahl \
         total",
    ),
    (Poe, "poe powered"),
    (Copper, "copper rj45 kupfer"),
    (Sfp, "sfp sfps fibre fiber lwl glasfaser"),
    (
        Watt,
        "watt watts w power budget poebudget leistung consumption leistungsaufnahme \
         stromverbrauch",
    ),
    (
        Label,
        "label labels beschriftung etikett aufkleber labelled labeled tag",
    ),
    (Vlan, "vlan vlans vlanid network netz netzwerk subnet"),
    (
        Sits,
        "user users occupant usedby seat desk nutzer benutzer mitarbeiter sitzplatz \
         arbeitsplatz employee person workplace workstation",
    ),
    (
        Mark,
        "mark status state zustand free frei reserved belegt inuse occupied",
    ),
    (
        Uplink,
        "uplink uplinks uplinkto hangson connectedto connected connectsto connection \
         upstream parent parentswitch fedfrom fedby linkedto attachedto pluggedinto \
         neighbour neighbor hangtan haengtan angeschlossen angeschlossenan verbunden \
         verbundenmit verbindung anbindung ubergeordnet zuleitung",
    ),
    (Own, "own local eigener eigen lokal lokaler"),
    (
        From,
        "from source src von quelle start aend enda sidea aside seitea",
    ),
    (
        To,
        "to destination dest dst target nach ziel end far farend remote bend endb sideb \
         bside seiteb zend endz bis gegenstelle peer",
    ),
    (
        Panel,
        "panel panels patchpanel patchpanels pp patch patchfeld rangierfeld",
    ),
    (
        Jack,
        "jack jacks outlet outlets walljack wallport walloutlet faceplate socket drop \
         datapoint dose netzwerkdose anschlussdose datendose netzdose tae steckdose",
    ),
    (
        Cable,
        "cable cables cord lead patchcord patchcable kabel patchkabel leitung strecke \
         link",
    ),
    (Colour, "colour color farbe"),
    (Length, "length lange laenge len distance"),
    (
        Person,
        "contact contacts contactperson kontakt ansprechpartner ansprechperson \
         caretaker janitor hausmeister hausmeisterin hauswart call whomtocall manager \
         responsible verantwortlich verantwortlicher zustandig",
    ),
    (
        Key,
        "key keys schlussel schluessel schlusselnummer keynumber keyno",
    ),
    (
        Holder,
        "holder keyholder schlusseltrager schlusselinhaber whohasthekey",
    ),
    (
        Hours,
        "hours openinghours access accesshours offnungszeiten zugang zugangszeiten \
         zeiten zutritt",
    ),
    (
        Phone,
        "phone telephone tel mobile cell phonenumber telefon telefonnummer telefonnr \
         handy mobil mobilnummer ext extension durchwahl dw",
    ),
    (
        Login,
        "login username loginname benutzername anmeldename account",
    ),
    (
        Number,
        "no nos nr number numbers num nummer nummern id ids identifier kennung",
    ),
    (
        Running,
        "lfd lfdnr lfnr laufendenummer index idx row line zeile sno srno seq sequence \
         rowid",
    ),
    (
        HowMany,
        "floors levels storeys stories etagen stockwerke geschosse",
    ),
    (
        Other,
        "email mail price cost preis kosten link url photo foto picture image version \
         firmware ios software os speed duplex geschwindigkeit updated modified changed \
         geandert checked gepruft supplier invoice rechnung gateway mask netmask \
         subnetmask dns coordinates latitude longitude gps company firma",
    ),
];

/// Words of languages that put it at the beginning: *bâtiment principal*,
/// *رقم المنفذ*.
const AT_THE_BEGINNING: &[(Sense, &str)] = &[
    (Name, "nom nombre denominacion nome اسم الاسم"),
    (
        Thing(G::Switch),
        "commutateur conmutador سويتش سويج محول مبدل",
    ),
    (Thing(G::Camera), "camara camaras كاميرا كاميرات"),
    (Thing(G::AccessPoint), "borne puntodeacceso"),
    (Thing(G::Printer), "imprimante impresora طابعة"),
    (
        AnyThing,
        "appareil equipement materiel equipo dispositivo جهاز الجهاز معدات",
    ),
    (Kind, "genre tipo categorie categoria نوع النوع"),
    (Model, "modele modelo reference referencia موديل طراز"),
    (
        Maker,
        "fabricant marque constructeur fabricante marca الشركةالمصنعة ماركة",
    ),
    (
        Serial,
        "numerodeserie ndeserie numeroserie serie تسلسلي التسلسلي",
    ),
    (Asset, "inventaire inventario"),
    (Ip, "adresseip direccionip عنوانip"),
    (Address, "direccion rue calle عنوان العنوان"),
    (Use, "usage utilisation uso fonction funcion استخدام"),
    (Owner, "proprietaire propietario المالك"),
    (Bought, "achat compra شراء"),
    (Warranty, "garantia ضمان الضمان"),
    (Date, "fecha تاريخ"),
    (
        Notes,
        "remarque remarques commentaire commentaires observacion observaciones notas \
         nota comentario comentarios ملاحظة ملاحظات وصف",
    ),
    (Place(P::Site), "sitio sede موقع الموقع فرع"),
    (
        Place(P::Building),
        "batiment bat immeuble edificio edif bloque مبنى المبنى مبني عمارة بناية",
    ),
    (
        Place(P::Floor),
        "niveau piso planta nivel طابق الطابق دور الدور",
    ),
    (
        Place(P::Room),
        "salle piece bureau sala habitacion oficina aula غرفة الغرفة مكتب قاعة",
    ),
    (Place(P::Closet), "local localtechnique cuarto"),
    (
        Place(P::Rack),
        "baie armoire coffret armario gabinete راك كابينة خزانة",
    ),
    (
        AnyPlace,
        "emplacement lieu localisation ubicacion lugar localizacion المكان مكان",
    ),
    (Unit, "unidad unite"),
    (Height, "hauteur altura ارتفاع"),
    (Port, "puerto prise منفذ المنفذ بورت"),
    (Ports, "puertos منافذ المنافذ بورتات"),
    (Count, "nombrede cantidad quantite nbre nb عدد"),
    (Label, "etiquette etiqueta ملصق"),
    (Sits, "utilisateur usuario occupe المستخدم مستخدم"),
    (Mark, "etat statut estado الحالة حالة"),
    (
        Uplink,
        "raccordea raccorde reliea relie connectea connecte conectadoa conectado \
         branchesur branche متصل متصلب مربوط",
    ),
    (From, "depart origine origen desde من"),
    (To, "arrivee vers destino hasta الى"),
    (Panel, "panneau bandeau باتشبانل"),
    (Jack, "prisemurale roseta مأخذ ماخذ"),
    (Cable, "cordon cables كابل كيبل سلك"),
    (Colour, "couleur لون اللون"),
    (Length, "longueur longitud طول الطول"),
    (
        Person,
        "contacto gardien conserje encargado مسؤول المسؤول حارس",
    ),
    (Key, "cle clef llave مفتاح"),
    (Hours, "horaires horaire horario مواعيد"),
    (Phone, "telefono movil هاتف الهاتف جوال تلفون"),
    (Number, "numero num رقم"),
    (HowMany, "etages niveaux pisos plantas طوابق الطوابق ادوار"),
    (Other, "correo courriel prix precio سعر"),
];

/// Words that say nothing in a heading.
const FILLING: &str = "\
    the of a an and or is in on at for der die das des dem den im am und oder fur fuer de du \
    la le les l d et ou del los las el y o en para pour its it this please bitte current \
    aktuell في و ال";

/// Every word of the tables below, by itself.
struct Words {
    senses: HashMap<&'static str, (Sense, bool)>,
    places: HashMap<&'static str, (PlaceKind, &'static str)>,
    floors: HashMap<&'static str, &'static str>,
    things: HashMap<&'static str, GearKind>,
    /// The words the program itself has for each kind of thing.
    labels: HashMap<String, GearKind>,
}

fn by_word<T: Copy>(table: impl Iterator<Item = (T, &'static str)>) -> HashMap<&'static str, T> {
    let mut all = HashMap::new();
    for (what, words) in table {
        for word in words.split_whitespace() {
            all.entry(word).or_insert(what);
        }
    }
    all
}

fn words() -> &'static Words {
    static WORDS: OnceLock<Words> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut senses = HashMap::new();
        for (table, at_the_end) in [(AT_THE_END, true), (AT_THE_BEGINNING, false)] {
            for (sense, words) in table {
                for word in words.split_whitespace() {
                    senses.entry(word).or_insert((*sense, at_the_end));
                }
            }
        }
        Words {
            senses,
            places: by_word(
                PLACE_WORDS
                    .iter()
                    .map(|(kind, word, words)| ((*kind, *word), *words)),
            ),
            floors: by_word(FLOORS.iter().map(|(core, words)| (*core, *words))),
            things: by_word(THING_WORDS.iter().map(|(kind, words)| (*kind, *words))),
            labels: GearKind::ALL
                .iter()
                .filter(|kind| **kind != G::Unknown)
                .map(|kind| (fold(kind.label()).key, *kind))
                .rev()
                .collect(),
        }
    })
}

/// What one word says, and whether its language puts what a phrase is about
/// at the end.
fn sense_of(word: &str) -> Option<(Sense, bool)> {
    let words = words();
    let folded = fold(word);
    let known = |key: &str| words.senses.get(key).copied();
    if let Some(sense) = folded.keys().find_map(known) {
        return Some(sense);
    }
    // The Arabic article is written together with its word.
    folded.key.strip_prefix("ال").and_then(known)
}

/// What the words of a heading are about, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Senses {
    pub all: Vec<Sense>,
    /// Whether every word of it is known, or the one that counts.
    pub sure: bool,
}

impl Senses {
    pub fn has(&self, sense: Sense) -> bool {
        self.all.contains(&sense)
    }

    pub fn thing(&self) -> Option<GearKind> {
        self.all.iter().find_map(|sense| match sense {
            Thing(kind) => Some(*kind),
            _ => None,
        })
    }

    pub fn place(&self) -> Option<PlaceKind> {
        self.all.iter().find_map(|sense| match sense {
            Place(kind) => Some(*kind),
            _ => None,
        })
    }
}

/// Take a heading apart: *Raumnummer*, *Switch Name*, *رقم المنفذ*.
pub fn senses(heading: &str) -> Senses {
    // Brackets hold a unit or a hint, which others read ([`unit_of`]).
    let plain = without_brackets(heading);
    let plain = if plain.trim().is_empty() {
        heading.to_owned()
    } else {
        plain
    };
    // `S/N`, `Rack-U`, `IP address`: all of it as one word first.
    let whole: String = plain.chars().filter(|ch| ch.is_alphanumeric()).collect();
    if let Some((sense, _)) = sense_of(&whole).filter(|_| !plain.contains('#')) {
        return Senses {
            all: vec![sense],
            sure: true,
        };
    }
    let words: Vec<&str> = plain
        .split(|ch: char| !(ch.is_alphanumeric() || ch == '#'))
        .filter(|word| !word.is_empty())
        .collect();
    let mut all: Vec<Sense> = Vec::new();
    let mut first_counts = false;
    let mut known_first = false;
    let mut last_known = false;
    let mut unknown = 0;
    let mut at = 0;
    let mut seen = 0;
    while at < words.len() {
        // Two words that are one: "number of", "serial no", "connected to".
        let two = words
            .get(at + 1)
            .map(|next| format!("{}{next}", words[at]))
            .and_then(|two| sense_of(&two));
        let (found, step): (Vec<(Sense, bool)>, usize) = if let Some(sense) = two {
            (vec![sense], 2)
        } else if words[at] == "#" {
            // `# Ports` counts, `Port #` numbers.
            let sense = if at == 0 && words.len() > 1 {
                Count
            } else {
                Number
            };
            (vec![(sense, true)], 1)
        } else {
            (parts_of(words[at]), 1)
        };
        let is_filling = found.is_empty() && is_filling(words[at])
            || words[at].chars().all(|ch| ch.is_ascii_digit());
        at += step;
        if is_filling {
            continue;
        }
        last_known = !found.is_empty();
        if found.is_empty() {
            unknown += 1;
        } else if seen == 0 {
            known_first = true;
            first_counts = found.iter().any(|(_, at_the_end)| !at_the_end);
        }
        seen += 1;
        all.extend(found.into_iter().map(|(sense, _)| sense));
    }
    let sure = !all.is_empty() && (unknown == 0 || last_known || (known_first && first_counts));
    Senses { all, sure }
}

fn is_filling(word: &str) -> bool {
    let word = fold(word).key;
    FILLING.split_whitespace().any(|filling| filling == word)
}

/// One word, or the two of a compound: *Gebäudename*, *Switchport*.
fn parts_of(word: &str) -> Vec<(Sense, bool)> {
    if let Some(sense) = sense_of(word) {
        return vec![sense];
    }
    let folded = fold(word);
    for key in folded.keys() {
        // Three letters at least on either side: `ip` and `ap` are in half of
        // all words.
        let cuts = key
            .char_indices()
            .map(|(at, _)| at)
            .filter(|at| key[..*at].chars().count() >= 3 && key[*at..].chars().count() >= 3);
        for cut in cuts {
            let (first, second) = (&key[..cut], &key[cut..]);
            let Some(second) = sense_of(second) else {
                continue;
            };
            let first = [
                Some(first),
                first.strip_suffix('s'),
                first.strip_suffix('n'),
            ]
            .into_iter()
            .flatten()
            .find_map(sense_of);
            if let Some(first) = first {
                return vec![first, second];
            }
        }
    }
    Vec::new()
}

fn without_brackets(text: &str) -> String {
    let mut depth = 0_u32;
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

/// The unit a heading gives: `m` for *Length (m)* and *Länge in m*.
pub fn unit_of(heading: &str) -> Option<String> {
    const UNITS: &[&str] = &[
        "m", "cm", "mm", "ft", "feet", "in", "inch", "meter", "metre", "meters", "metres", "zoll",
        "w", "watt", "watts", "u", "he", "ru", "م",
    ];
    let inside = heading
        .split(['(', '[', ')', ']'])
        .skip(1)
        .step_by(2)
        .map(str::to_owned);
    let after = heading
        .rsplit_once(" in ")
        .map(|(_, unit)| unit.trim().to_owned());
    inside
        .chain(after)
        .map(|unit| fold(&unit).key)
        .find(|unit| UNITS.contains(&unit.as_str()))
}

/// A place as somebody wrote it, taken apart: `Bldg. B` is a building, and
/// `b` is which.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlaceName {
    pub kind: PlaceKind,
    /// What is left without the word for the kind, folded: two spellings with
    /// the same are the same place.
    pub core: String,
    /// The word for the kind, written out, as a new place gets it: `Building`
    /// for *Bldg.*
    pub word: &'static str,
    pub after: bool,
}

/// Words that say what a place is, with the spelling a new one gets.
const PLACE_WORDS: &[(PlaceKind, &str, &str)] = &[
    (P::Building, "Building", "building bldg bld blg build"),
    (P::Building, "Gebäude", "gebaude gebaeude geb"),
    (P::Building, "Haus", "haus"),
    (P::Building, "House", "house"),
    (P::Building, "Block", "block blk"),
    (P::Building, "Tower", "tower turm"),
    (P::Building, "Hall", "hall"),
    (P::Building, "Halle", "halle"),
    (P::Building, "Bâtiment", "batiment bat"),
    (P::Building, "Edificio", "edificio edif"),
    (P::Building, "مبنى", "مبنى المبنى مبني"),
    (P::Floor, "Floor", "floor flr fl storey story"),
    (P::Floor, "Level", "level lvl"),
    (
        P::Floor,
        "Etage",
        "etage stockwerk stock og obergeschoss ebene geschoss",
    ),
    (P::Floor, "Étage", "niveau"),
    (P::Floor, "Piso", "piso planta"),
    (P::Floor, "الطابق", "طابق الطابق دور الدور"),
    (P::Room, "Room", "room rm office"),
    (P::Room, "Raum", "raum zimmer zi buro buero"),
    (P::Room, "Salle", "salle bureau"),
    (P::Room, "Sala", "sala aula oficina"),
    (P::Room, "غرفة", "غرفة الغرفة مكتب قاعة"),
    (
        P::Closet,
        "Closet",
        "closet commsroom telecomroom wiringcloset",
    ),
    (P::Closet, "IDF", "idf"),
    (P::Closet, "MDF", "mdf"),
    (
        P::Closet,
        "Verteiler",
        "verteiler verteilerraum uv edvraum technikraum netzwerkraum",
    ),
    (P::Closet, "Serverraum", "serverraum"),
    (P::Closet, "Server room", "serverroom"),
    (P::Rack, "Rack", "rack"),
    (P::Rack, "Cabinet", "cabinet cab"),
    (P::Rack, "Schrank", "schrank netzwerkschrank serverschrank"),
    (P::Rack, "Baie", "baie armoire coffret"),
    (P::Rack, "Armario", "armario"),
    (P::Rack, "راك", "راك كابينة"),
    (P::Site, "Site", "site"),
    (P::Site, "Campus", "campus"),
    (P::Site, "Standort", "standort"),
    (P::Area, "Wing", "wing"),
    (P::Area, "Area", "area"),
    (P::Area, "Zone", "zone"),
    (P::Area, "Trakt", "trakt"),
    (P::Area, "Corridor", "corridor"),
    (P::Mast, "Mast", "mast"),
    (P::Mast, "Pole", "pole"),
    (P::Store, "Store", "store storage"),
    (P::Store, "Lager", "lager"),
    (P::Outdoor, "Gate", "gate tor بوابة"),
];

/// Names of floors that have no number, and what they are alike.
const FLOORS: &[(&str, &str)] = &[
    (
        "ground",
        "ground groundfloor gf eg erdgeschoss parterre rdc rezdechaussee plantabaja pb \
         الارضي",
    ),
    (
        "basement",
        "basement bsmt ug untergeschoss keller cellar soussol sotano القبو البدروم",
    ),
    ("attic", "attic loft dg dachgeschoss dachboden grenier"),
    ("roof", "roof rooftop dach toit azotea السطح"),
];

/// Take a place's name apart. `None` where no word in it says what it is.
pub fn place_name(text: &str) -> Option<PlaceName> {
    if let Some(floor) = floor_word(text) {
        return Some(floor);
    }
    let words: Vec<&str> = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let kinds = |word: &str| {
        let folded = fold(word);
        folded
            .keys()
            .find_map(|key| self::words().places.get(key).copied())
    };
    // Two words that are one: "server room", "comms room".
    let pairs = words.len().saturating_sub(1);
    let two = (0..pairs).find_map(|at| {
        let two = format!("{}{}", words[at], words[at + 1]);
        kinds(&two).map(|known| (at, 2, known))
    });
    let one = || {
        words
            .iter()
            .enumerate()
            .find_map(|(at, word)| kinds(word).map(|known| (at, 1, known)))
    };
    let (at, count, (kind, word)) = two
        .or_else(one)
        .or_else(|| glued(&words).map(|it| (0, 0, it)))?;
    let rest: Vec<&str> = if count == 0 {
        // `Geb12`, `Raum204`: the word and what it is are one.
        vec![words[0].trim_start_matches(char::is_alphabetic)]
    } else {
        words
            .iter()
            .enumerate()
            .filter(|(i, _)| !(at..at + count).contains(i))
            .map(|(_, word)| *word)
            .filter(|word| {
                !matches!(
                    fold(word).key.as_str(),
                    "no" | "nr" | "number" | "nummer" | "the"
                )
            })
            .collect()
    };
    let mut core = rest
        .iter()
        .map(|word| without_ordinal(&fold(word).key).to_owned())
        .collect::<Vec<_>>()
        .join("-");
    if kind == P::Floor && is_below(text) {
        core.insert(0, '-');
    }
    Some(PlaceName {
        kind,
        core,
        word,
        after: at > 0,
    })
}

/// `Geb12`: letters that are a word for a place, and then digits.
fn glued(parts: &[&str]) -> Option<(PlaceKind, &'static str)> {
    let [word] = parts else { return None };
    let letters = word.trim_end_matches(|ch: char| ch.is_ascii_digit());
    if letters.len() == word.len() || !letters.chars().all(char::is_alphabetic) {
        return None;
    }
    let folded = fold(letters);
    folded
        .keys()
        .filter(|key| key.len() >= 3)
        .find_map(|key| words().places.get(key).copied())
}

fn floor_word(text: &str) -> Option<PlaceName> {
    let folded = fold(text);
    folded.keys().find_map(|key| {
        let plain: String = key.chars().filter(|ch| ch.is_alphanumeric()).collect();
        let core = words().floors.get(plain.as_str())?;
        Some(PlaceName {
            kind: P::Floor,
            core: (*core).to_owned(),
            word: "Floor",
            after: false,
        })
    })
}

/// `2nd` is 2, `1er` is 1.
fn without_ordinal(word: &str) -> &str {
    for end in ["st", "nd", "rd", "th", "er", "eme", "e"] {
        if let Some(number) = word.strip_suffix(end)
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
        {
            return number;
        }
    }
    word
}

/// What a name is compared by where no word in it says what it is: `2nd` is
/// `2`, and `B-12` is `b-12`.
pub fn core(text: &str) -> String {
    let words = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| without_ordinal(&fold(word).key).to_owned())
        .collect::<Vec<_>>()
        .join("-");
    format!("{}{words}", if is_below(text) { "-" } else { "" })
}

/// `-1`, `Floor -2`: below the ground. Names are compared without their
/// dashes, and this one is no dash: two floors would be one.
pub fn is_below(text: &str) -> bool {
    let mut before = ' ';
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '-' | '\u{2212}' | '\u{2013}')
            && before.is_whitespace()
            && chars.peek().is_some_and(|next| next.is_numeric())
        {
            return true;
        }
        before = ch;
    }
    false
}

/// Short forms that are written out in the name of a new place.
const SHORT: &str = "bldg bld blg build geb blk flr fl lvl rm zi bat edif cab";

/// A name with its short word written out: `Bldg. B` is `Building B`, `Geb12`
/// `Gebäude 12`. `None` where there is nothing to write out.
pub fn spelled(text: &str) -> Option<String> {
    let is_short = |word: &str| {
        let key = fold(word.trim_end_matches('.')).key;
        SHORT.split(' ').any(|short| short == key)
    };
    let full = |word: &str| {
        let folded = fold(word.trim_end_matches('.'));
        folded
            .keys()
            .find_map(|key| words().places.get(key).copied())
            .map(|(_, word)| word)
    };
    let text = text.trim();
    if fold(text).key == "ground" {
        return Some("Ground floor".into());
    }
    if let Some((word, digits)) = text
        .find(|ch: char| ch.is_ascii_digit())
        .filter(|at| *at > 0 && text[*at..].bytes().all(|byte| byte.is_ascii_digit()))
        .map(|at| text.split_at(at))
        && word.chars().all(|ch| ch.is_alphabetic() || ch == '.')
        && is_short(word)
    {
        return full(word).map(|full| format!("{full} {digits}"));
    }
    let mut changed = false;
    let written: Vec<String> = text
        .split_whitespace()
        .map(|word| match is_short(word).then(|| full(word)).flatten() {
            Some(full) if !changed => {
                changed = true;
                full.to_owned()
            }
            _ => word.to_owned(),
        })
        .collect();
    changed.then(|| written.join(" "))
}

/// `Building B Floor 2`, `Bldg B, 2nd floor, room 204`: several places in one
/// text with no sign between them, or only commas. From the top down.
pub fn levels(text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = text
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() > 1 {
        let all: Option<Vec<Vec<String>>> = parts
            .iter()
            .map(|part| levels(part).or_else(|| place_name(part).map(|_| vec![(*part).to_owned()])))
            .collect();
        return all.map(|all| all.concat());
    }
    let tokens: Vec<&str> = text
        .split_whitespace()
        .filter(|word| !matches!(*word, "-" | "–" | "/"))
        .collect();
    let kind = |word: &str| {
        let folded = fold(word.trim_end_matches('.'));
        folded
            .keys()
            .find_map(|key| words().places.get(key).copied())
            .map(|(kind, _)| kind)
    };
    let named: Vec<(usize, PlaceKind)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(at, word)| Some((at, kind(word)?)))
        .collect();
    // From a building down to a room, and not the "Server room" of "Room".
    let falls = named.windows(2).all(|two| two[0].1 < two[1].1);
    if named.len() < 2 || !falls {
        return None;
    }
    let is_which = |word: &str| {
        word.chars().count() <= 4
            && (word.chars().count() == 1 || word.chars().any(|ch| ch.is_numeric()))
    };
    let mut levels = Vec::new();
    let mut at = 0;
    for (word, _) in named {
        // `Floor 2` and `2 Floor`.
        if word == at && tokens.get(at + 1).is_some_and(|next| is_which(next))
            || word == at + 1 && is_which(tokens[at])
        {
            levels.push(format!("{} {}", tokens[at], tokens[at + 1]));
            at += 2;
        } else {
            return None;
        }
    }
    (at == tokens.len()).then_some(levels)
}

/// The word a new place gets in front of a bare `B`, where the heading or the
/// kind says what it is.
pub fn word_for(kind: PlaceKind, heading: Option<&str>) -> Option<String> {
    let own = heading.and_then(|heading| {
        let name = place_name(heading).filter(|name| name.kind == kind)?;
        // As the list spells it, where its heading is that word and no more;
        // a name begins with a capital all the same.
        let is_word = name.core.is_empty() && heading.trim().chars().all(char::is_alphabetic);
        Some(
            if is_word
                && fold(heading)
                    .keys()
                    .any(|key| words().places.contains_key(key))
            {
                let mut letters = heading.trim().chars();
                letters
                    .next()
                    .into_iter()
                    .flat_map(char::to_uppercase)
                    .chain(letters)
                    .collect()
            } else {
                name.word.to_owned()
            },
        )
    });
    if own.is_some() {
        return own;
    }
    let word = match kind {
        P::Building => "Building",
        P::Floor => "Floor",
        P::Room => "Room",
        P::Closet => "Closet",
        P::Rack => "Rack",
        P::Area => "Area",
        P::Mast => "Mast",
        P::Site | P::Outdoor | P::Store => return None,
    };
    Some(word.to_owned())
}

/// What a thing is, by the words people use for it.
const THING_WORDS: &[(GearKind, &str)] = &[
    (
        G::UnmanagedSwitch,
        "unmanaged unmanagedswitch dumbswitch miniswitch desktopswitch \
         unmanagedpoeswitch kleinswitch",
    ),
    (
        G::Switch,
        "switch switches poeswitch managedswitch l2switch l3switch coreswitch \
         accessswitch distributionswitch smartswitch webmanagedswitch commutateur \
         conmutador سويتش سويج",
    ),
    (G::Router, "router routeur enrutador راوتر"),
    (G::Firewall, "firewall fw parefeu cortafuegos"),
    (
        G::Camera,
        "camera cam ipcamera ipcam cctv cctvcamera kamera dome domecamera bullet \
         bulletcamera ptz ptzcamera turret domekamera camara كاميرا",
    ),
    (
        G::Recorder,
        "recorder nvr dvr xvr rekorder videorecorder enregistreur grabador",
    ),
    (G::Encoder, "encoder videoencoder"),
    (
        G::Intercom,
        "intercom doorstation doorbell turstation tursprechanlage interphone",
    ),
    (
        G::AccessControl,
        "accesscontrol doorcontroller cardreader zutrittskontrolle",
    ),
    (
        G::AlarmPanel,
        "alarmpanel alarmsystem alarmanlage firealarm",
    ),
    (
        G::AccessPoint,
        "accesspoint ap wap wirelessap wifiap wlanap wifiaccesspoint borne bornewifi \
         puntodeacceso",
    ),
    (
        G::RadioBridge,
        "bridge wirelessbridge radiobridge richtfunk ptp airbridge",
    ),
    (
        G::WirelessController,
        "wirelesscontroller wlc wlancontroller wificontroller",
    ),
    (
        G::MediaConverter,
        "mediaconverter medienkonverter converter konverter fiberconverter \
         convertisseur",
    ),
    (
        G::Phone,
        "phone ipphone voip voipphone telephone telefon deskphone iptelefon",
    ),
    (
        G::Printer,
        "printer drucker copier mfp kopierer multifunction imprimante impresora طابعة",
    ),
    (G::Scanner, "scanner"),
    (G::Ups, "ups usv onduleur sai"),
    (G::Pdu, "pdu manageablepdu switchedpdu"),
    (
        G::Strip,
        "powerstrip steckdosenleiste multiprise regleta extension",
    ),
    (G::Server, "server serveur servidor سيرفر"),
    (G::Storage, "nas storage san"),
    (
        G::Computer,
        "pc computer workstation desktop laptop notebook rechner ordinateur حاسوب",
    ),
    (G::Tv, "tv television fernseher smarttv"),
    (G::Projector, "projector beamer"),
    (
        G::Injector,
        "injector poeinjector midspan injecteur poeinjektor",
    ),
    (
        G::Panel,
        "panel patchpanel patchfeld rangierfeld panneau panneaudebrassage",
    ),
    (
        G::JackPlate,
        "jack walljack outlet walloutlet faceplate walljackplate netzwerkdose datendose \
         dose prisemurale roseta",
    ),
];

/// What a thing is, where a word in the text says so.
pub fn thing_kind(text: &str) -> Option<GearKind> {
    let folded = fold(text);
    let find = |key: &str| words().things.get(key).copied();
    let by_word = GearKind::from_word(text.trim())
        .filter(|kind| *kind != G::Unknown)
        .or_else(|| words().labels.get(&folded.key).copied());
    if let Some(kind) = by_word.or_else(|| folded.keys().find_map(find)) {
        return Some(kind);
    }
    // "8-port unmanaged PoE switch": the first that is known, and a word that
    // says more goes before one that says less.
    let parts: Vec<String> = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| fold(word).key)
        .collect();
    let pairs = parts.windows(2).map(|two| two.concat());
    let kinds: Vec<GearKind> = pairs
        .chain(parts.iter().cloned())
        .filter_map(|word| find(&word))
        .collect();
    let mentions = |kind| kinds.contains(&kind);
    if mentions(G::UnmanagedSwitch) {
        return Some(G::UnmanagedSwitch);
    }
    kinds.first().copied()
}

/// What the beginning of a name says it is, as people number their things:
/// `CAM-12`, `AP-3`, `UPS-1`. Only where the beginning stands alone.
pub fn kind_by_name(name: &str) -> Option<GearKind> {
    let begin: String = name.chars().take_while(|ch| ch.is_alphabetic()).collect();
    let rest = &name[begin.len()..];
    let stands_alone = rest.is_empty()
        || rest.starts_with(|ch: char| ch.is_ascii_digit() || matches!(ch, '-' | '_' | ' ' | '.'));
    if !stands_alone {
        return None;
    }
    Some(match fold(&begin).key.as_str() {
        "cam" | "camera" | "kamera" | "cctv" | "ipc" | "ipcam" | "كاميرا" => G::Camera,
        "nvr" | "dvr" | "xvr" => G::Recorder,
        "ap" | "wap" | "wlan" => G::AccessPoint,
        "ups" | "usv" => G::Ups,
        "pp" | "panel" | "patchpanel" | "patchfeld" => G::Panel,
        "prn" | "printer" | "drucker" => G::Printer,
        "sw" | "switch" | "asw" | "dsw" | "csw" | "سويتش" | "سويج" => G::Switch,
        "fw" | "firewall" => G::Firewall,
        "rtr" | "router" => G::Router,
        "srv" | "server" => G::Server,
        "nas" => G::Storage,
        "pdu" => G::Pdu,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_heading_says_what_it_is_about_in_any_of_the_languages() {
        for (heading, all) in [
            ("Name", vec![Name]),
            ("Switch Name", vec![Thing(G::Switch), Name]),
            ("SwitchName", vec![Thing(G::Switch), Name]),
            ("Gebäudename", vec![Place(P::Building), Name]),
            ("Raumnummer", vec![Place(P::Room), Number]),
            ("S/N", vec![Serial]),
            ("Serial No.", vec![Serial]),
            ("Serien-Nr.", vec![Serial]),
            ("# Ports", vec![Count, Ports]),
            ("Port #", vec![Port, Number]),
            ("Number of ports", vec![Count, Ports]),
            ("Patch Panel Port", vec![Panel, Port]),
            ("Connected to", vec![Uplink]),
            ("hängt an", vec![Uplink]),
            ("Uplink Port", vec![Uplink, Port]),
            ("Switchport", vec![Thing(G::Switch), Port]),
            ("IP-Adresse", vec![Ip]),
            ("MAC Address", vec![Mac]),
            ("Bâtiment", vec![Place(P::Building)]),
            ("رقم المنفذ", vec![Number, Port]),
            ("المبنى", vec![Place(P::Building)]),
            ("Länge in m", vec![Length]),
            ("Length (m)", vec![Length]),
        ] {
            let senses = senses(heading);
            // "in m" leaves a word nobody knows, and the length still counts.
            assert_eq!(senses.all, all, "{heading}");
        }
    }

    #[test]
    fn a_word_nobody_knows_counts_where_the_language_puts_the_weight() {
        assert!(senses("Main building").sure);
        assert!(!senses("Building inspector").sure);
        assert!(senses("Bâtiment principal").sure);
        assert!(!senses("Lorem ipsum").sure);
        assert!(!senses("").sure);
    }

    #[test]
    fn the_unit_stands_in_the_heading() {
        assert_eq!(unit_of("Length (m)").as_deref(), Some("m"));
        assert_eq!(unit_of("Länge in cm").as_deref(), Some("cm"));
        assert_eq!(unit_of("Length [ft]").as_deref(), Some("ft"));
        assert_eq!(unit_of("Name (old)"), None);
        assert_eq!(unit_of("Length"), None);
    }

    #[test]
    fn many_spellings_of_a_place_are_one() {
        let core = |text: &str| place_name(text).map(|name| (name.kind, name.core));
        let b = Some((P::Building, "b".to_owned()));
        for text in [
            "Building B",
            "Bldg B",
            "bldg. b",
            "Geb. B",
            "B Building",
            "Bâtiment B",
            "BLDG-B",
        ] {
            assert_eq!(core(text), b, "{text}");
        }
        for text in [
            "Floor 2",
            "2nd floor",
            "2. OG",
            "Level 2",
            "2. Stock",
            "2ème étage",
            "Etage 2",
        ] {
            assert_eq!(core(text), Some((P::Floor, "2".into())), "{text}");
        }
        for text in ["EG", "Ground floor", "GF", "Erdgeschoss", "RDC"] {
            assert_eq!(core(text), Some((P::Floor, "ground".into())), "{text}");
        }
        assert_eq!(core("Raum204"), Some((P::Room, "204".into())));
        assert_eq!(core("Room No. 204"), Some((P::Room, "204".into())));
        assert_eq!(core("Server room 1"), Some((P::Closet, "1".into())));
        assert_eq!(core("B"), None);
        assert_eq!(core("SW-B2"), None);
        assert_eq!(core("HQ"), None);
    }

    #[test]
    fn a_thing_is_called_what_people_call_it() {
        for (text, kind) in [
            ("unmanaged", Some(G::UnmanagedSwitch)),
            ("8-port unmanaged PoE switch", Some(G::UnmanagedSwitch)),
            ("PoE-Switch", Some(G::Switch)),
            ("Kamera", Some(G::Camera)),
            ("Dome camera", Some(G::Camera)),
            ("Patch panel", Some(G::Panel)),
            ("USV", Some(G::Ups)),
            ("wall jack", Some(G::JackPlate)),
            ("access_point", Some(G::AccessPoint)),
            ("access point", Some(G::AccessPoint)),
            ("TL-SG108", None),
            ("unknown", None),
        ] {
            assert_eq!(thing_kind(text), kind, "{text}");
        }
        assert_eq!(kind_by_name("CAM-12"), Some(G::Camera));
        assert_eq!(kind_by_name("AP 3"), Some(G::AccessPoint));
        assert_eq!(kind_by_name("SWEDEN-1"), None);
        assert_eq!(kind_by_name("ATTIC-B"), None);
    }

    #[test]
    fn a_short_word_is_written_out_in_a_new_name() {
        for (text, name) in [
            ("Bldg B", Some("Building B")),
            ("bldg. 12", Some("Building 12")),
            ("Geb12", Some("Gebäude 12")),
            ("Fl. 2", Some("Floor 2")),
            ("Ground", Some("Ground floor")),
            ("Building B", None),
            ("Library", None),
        ] {
            assert_eq!(spelled(text).as_deref(), name, "{text}");
        }
    }

    #[test]
    fn several_places_in_one_text_are_taken_apart() {
        for (text, parts) in [
            ("Building B Floor 2", Some("Building B|Floor 2")),
            (
                "Bldg B, 2nd floor, room 204",
                Some("Bldg B|2nd floor|room 204"),
            ),
            (
                "Building B - Floor 2 - Room 204",
                Some("Building B|Floor 2|Room 204"),
            ),
            ("Building B 2nd floor", Some("Building B|2nd floor")),
            ("Building B", None),
            ("Server room", None),
            ("Library, Smith", None),
        ] {
            assert_eq!(
                levels(text).map(|parts| parts.join("|")).as_deref(),
                parts,
                "{text}"
            );
        }
    }
}
