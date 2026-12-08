# Skyshot: sljedeći koraci

Zajednička lista za Zorana i obje sesije (Mac i Windows). Pisana na bosanskom jer je podsjetnik
za vlasnika; tekst u samom programu ostaje engleski. Svaka sesija dopisuje svoj dio i briše ono
što je urađeno. Zadnja izmjena: 1. 12. 2026.

## U radu: velika prerada trake, alata i animacija (za 1.11.0)

Zoranove odluke (30. 11. i 1. 12. 2026., iz klikabilnog prototipa `dist/prototype/toolbar.html`):
kratka traka sa sedam porodica alata i drugim redom (varijante, boje, debljina) samo dok je alat
izabran; novi alati (strelica s dva kraja, savijanje svake strelice, olovka, marker rukom,
oblačić, pikselizacija, reflektor, lupa, trokut, zvijezda, kvačica); sve oznake se naknadno
premještaju i mijenjaju; animacije "brzo i meko" svuda; sve u JEDNOJ probnoj kopiji.

- Urađeno u zajedničkom kodu i na Windowsu: traka, drugi red, svi novi alati, savijanje,
  premještanje, Shift, "sjedanje" oznake, poništavanje koje izblijedi, novi meni na desni klik
  s ikonama i animacijom, ikone na 20 jedinica.
- Mac: urađeno. `ov.shift` iz modifierFlags (i kad se pritisne samo Shift), proba svih alata
  `SKYSHOT_TOOLS_TEST` na Retini s ležećom i uspravnom trakom: svih 18 varijanti radi, Shift
  drži liniju vodoravnom, Delete briše. Nije probano rukom.
- Stanje 1. 12. 2026.: Zoran je probao rukom na oba računara i kaže "za sada mi je dobro"
  (probna kopija cef4d33 na PC-u i na Macu). Poslije prve probe još ugrađeno: red centriran uz
  uspravnu traku, ruka iznad oznake, pomjeranje teksta, tekst na pločici, rep oblačića, jačina
  zamućenja i pikselizacije, lupa koja se prevlači preko detalja, zakačena slika bez kašnjenja,
  animacije u meniju ikone i u istoriji, lakše hvatanje oblika (isprekidani okvir je izbačen).
- Prije objave 1.11.0: Codex pregleda cijeli kod, traži greške, pravi tri slike za stranicu s
  novom trakom i daje ocjenu (prompt: `dist/codex/PROMPT.txt`, rezultat u `dist/codex/out/`).
  Zatim ispravke nalaza, nove slike na stranici, pa 1.11.0 kad Zoran kaže.
- Veličina: granica je 3 MB (Zoranova riječ, 1. 12. 2026.), ne 2 MB; ništa se ne žrtvuje
  zbog veličine (originalna ikona i puna brzina uparivanja su vraćeni). Program je
  2.021.376 bajta (1.10.0: 1.915.392).
- Svih 38 Codexovih nalaza je ispravljeno (red u FEATURES.md); slika A je na stranici
  (`site/assets/markup.webp`, `share.png`), stranica se objavljuje tek sa 1.11.0.
- Poslije Zoranove ručne probe (1. 12. 2026.): desni klik na ikonu, kačenje u istoriji, dvije
  nove postavke istorije (red "From the owner's hand test" u FEATURES.md). Prije objave
  1.11.0: drugi, manji Codexov pregled samo izmjena od 13ffef9 (prompt:
  `dist/codex/PROMPT2.txt`), pa Zoranova ručna proba.
- Sve ostalo s liste (prečice "ponovi zadnje područje" i "aktivni prozor", sličica u uglu,
  skraćivanje videa, automatsko zamućenje, tiha instalacija i winget, potpisivanje, Zoranove
  odluke) ostaje za drugi dan, po Zoranovoj želji.

## Objavljeno: 1.10.0 (30. 11. 2026.)

- **v1.10.0** je najnovije izdanje (oznaka na c259ea4), tri datoteke; Zoran je potvrdio u oba
  razgovora. `main` je ca2a54d; stranica ponovo objavljena, s novom slikom s oznakama
  (izmišljena prodavnica s greškom pri plaćanju) umjesto plana bašte.
- Šta donosi: lupa pri odabiru (koordinate, #RRGGBB, C kopira boju; na Macu tačke) i drugi
  klik na ikonu zatvara hvatanje.
- Ni 1.10.0 nije instalirana na Zoranove računare: ažurira je iz programa.
- Od 1.10.0 izgrađeni programi nemaju putanje s korisničkim imenom (lična Rust postavka
  `--remap-path-prefix` na oba računara, van repoa). Historija repoa je 30. 11. 2026.
  prepisana: svi commitovi su pod zoranmod i skrivenom adresom.
- Sljedeće (Zoranova ideja): dugme pravougaonika sa strelicom za izbor oblika (elipsa, linija,
  marker, popunjeni pravougaonik), zadnji izabrani se pamti. Codex pravi prijedlog slika za
  stranicu, da Zoran uporedi.

## Objavljeno: 1.9.0 (30. 11. 2026.)

- **v1.9.0** je najnovije izdanje (oznaka na 3cdda67), tri datoteke; Zoran je potvrdio u oba
  razgovora. `main` je 00616d5 (1.9.0 i stranica); stranica ponovo objavljena.
- Šta donosi: Copy text (peta stavka panela, Ctrl+Shift+PrtSc / Option+Shift+T, dugme Ctrl+T:
  okvir, riječi s linijom, biranje mišem, Copy ili Enter) i zakačen screenshot (Ctrl+F).
- Po Zoranovoj odluci 1.9.0 NIJE instalirana ni na PC ni na Mac: oba imaju probnu 1.8.0 i trebaju
  sama ponuditi 1.9.0. To je prva prava proba ažuriranja na Windowsu do kraja: Zoran javlja ishod.
- Naša slova: Windows čita tačno uz jezički paket (na Zoranovom PC-u dodat bosanski); Mac (Vision)
  nema bs/hr i sitan tekst gubi dio kvačica.
- Kod ostaje otvoren (GPL) za sada: Zoranova odluka 30. 11. 2026.

## Objavljeno: 1.8.0 (30. 11. 2026.)

- **v1.8.0** je najnovije izdanje (oznaka na 123cafd), tri datoteke; Zoran je potvrdio u oba
  razgovora. `main` je 0bd414f (1.8.0 i slike stranice iz 14c946d); stranica ponovo objavljena.
- Šta donosi: istorija sa zakačenim prozorom (iznad svega, providan dok miš nije na njemu),
  lijevi klik lijepi a desni samo kopira, znak "Pasted/Copied", zakačene stavke (ne ispadaju,
  preživljavaju Clear all, usklađuju se između računara). Meni na desktopu se NE radi (Zoranova
  odluka).
- Nije isprobano: ažuriranje 1.7.0 → 1.8.0 iz samog programa na Windowsu.

## Objavljeno: 1.7.0 (30. 11. 2026.)

- **v1.7.0** (oznaka na 2c7b22b), tri datoteke. Ažuriranje 1.6.0 → 1.7.0 isprobano na Macu do
  kraja, na Windowsu do instaliranja.

## Objavljeno: 1.6.0 (30. 11. 2026.)

- Izdanje **v1.6.0** je objavljeno kao najnovije (oznaka na e06dafc), s `Skyshot-mac.zip`,
  `Skyshot-Setup.exe` i `skyshot.exe`. Zoran je potvrdio u oba razgovora.
- Stranica je uživo: https://zoranmod.github.io/skyshot/ (GitHub Pages, workflow "Deploy
  website" na `main`, pokreće se ručno nakon izmjena u `site/`).
- `main` je ispred oznake samo za tekst i stranicu; program je isti kao u izdanju.
- Ažuriranje 1.5.0 → 1.6.0 kroz sam program: na Macu isprobano od početka do kraja (kopija
  izgrađena iz v1.5.0 našla je 1.6.0, zamijenila se, potpis prolazi, izvršni fajl isti kao u
  objavljenom zipu).
- Isto na Windowsu, do samog instaliranja: kopija izgrađena iz v1.5.0 (vlastiti config,
  `--check-update`, `SKYSHOT_UPDATE_ANSWER=update`, `SKYSHOT_UPDATE_TEST=1`) našla je 1.6.0,
  preuzela `Skyshot-Setup.exe`, provjerila da je program, da mu je verzija 1.6.0 i da mu
  kontrolni zbir odgovara opisanom; preuzeti fajl je isti kao objavljeni (cdd9e2ef…). Sam korak
  `--update` (zamjena u Program Files uz dozvolu Windowsa) nije pokrenut.
- Nije isprobano: prvi start nakon stvarno svježe instalacije (dobrodošlica sama). Na Windowsu se
  ne može probati dok Zoranov Skyshot radi (druga kopija odmah izađe); treba ga nakratko ugasiti.
- Slike panela na stranici (Windows i Mac) i slika za dijeljenje pokazuju 1.6.0.
- U toku: novi nezavisni pregled cijelog programa (Codex, novi razgovor); nalazi se provjeravaju
  u kodu prije popravke.

## Drugi nezavisni pregled (Codex, 30. 11. 2026., na 1.6.0): 74 nalaza

Izvještaj je kod Zorana (`Skyshot-1.6.0-audit.md`); nije u repozitoriju dok nalazi nisu
popravljeni. Svaki nalaz se prvo provjeri u kodu. Brojevi su iz izvještaja.

Visoki (7), stanje na grani `macos`:

- 01 Tekst koji stigne dok je "Share copied text" isključen više se ne uzima i ne ide u istoriju
  (`sync::take_text`, zajednički kod; oba sistema ga zovu pri startu i pri promjeni prekidača).
  Windows: isprobano s tri probne kopije. Mac: napisano s Windows strane, izgrađeno, nije isprobano.
- 02 Windows: Stop dok je snimanje pauzirano više ne snimi novi kadar (MP4 i GIF). Nije isprobano
  rukom.
- 03 Skrolanje i snimanje ne čuvaju oznake: kad oznake postoje, prvi klik (ili tipka, ili meni)
  samo upozori na dugmetu trake, drugi nastavlja (`Overlay::gate`, zajednički kod). Nije isprobano
  rukom ni na jednom sistemu.
- 04 Windows: ažuriranje vjeruje onome ko upravlja izdanjem na GitHubu (nema potpisa). Zoran je
  30. 11. 2026. odlučio da se potpisivanje NE uvodi. Ostaje kako jeste (provjera adrese,
  kontrolnog zbira i verzije).
- 05 Istorija briše samo vlastite fajlove (24 heks. cifre + `.png` / `-t.png`); folder se uklanja
  samo ako je prazan (zajednički kod).
- 06 Windows: nakon ažuriranja briše se samo preuzeti instalater i njegov folder ako je prazan,
  i to samo za `Skyshot-Update-<16 heks.>` direktno u Temp.
- 07 Slika s drugog računara: veličina se čita prije raspakivanja (najviše 100 MP), raspakuje se
  red po red i jedna po jedna (zajednički kod). Isprobano: slika između tri probne kopije.

Srednji (35), stanje na grani `macos`. Svi koje sam dirao potvrđeni su čitanjem koda.

Popravljeno (Windows i zajednički kod):

- 13 Windows: bitmapa za clipboard se pravi u memoriji popunjenoj nulama (dopuna redova).
- 14 Windows: površina prevelika da joj se bajtovi izbroje u 32 bita se odbija (`Layer::new`).
- 16 Snimak sačuvan na drugi disk: kopija se sada otvara za pisanje prije `sync_all` (prije je
  na Windowsu tiho ostajao na starom mjestu); privremeni fajl ima vlastito ime.
- 17 Kad se brojevi u imenu potroše ili su zauzeti, uzima se vlastito ime, nikad postojeći fajl.
- 18 Windows: Copy ili Save koji ne uspije ostavlja sliku otvorenu s oznakama; Save piše pored
  odredišta pa zamijeni cijeli fajl. Isprobano u probnoj kopiji (uspjeh i nepostojeći folder).
- 19 Cancel kod snimka: ako se fajl ne može obrisati, vraća mu se ime i javlja se gdje je.
- 25 Istorija se piše pored pa zamijeni (`config::write_safely`).
- 28 Probni način je samo `SKYSHOT_TESTS=1`; `--sync-test` traži i vlastiti `SKYSHOT_CONFIG_DIR`.
- 29 Windows: u istoriji izabrana slika ostaje izabrana po svom imenu, ne po praznom tekstu.
- 30 Esc pri uređivanju tekstualne oznake vraća oznaku; potvrda je vraća na isto mjesto u redoslijedu.
- 34 Kad izabrani folder nije dostupan, kaže se da se snima u uobičajeni (nota), ne tiho.
- 36 Windows: hvatanje koje Windows nije napravio nije screenshot; takav kadar se u snimku preskače.
- 38 Windows: odgođena provjera nove verzije ne ide ako je prekidač u međuvremenu isključen.
- 39 Windows: slika koja stigne iz grupe dobija oznaku da je Windowsov oblak ne šalje dalje.
- 42 Windows: instalater radi samo s cijelim putanjama iz okruženja.
- 23 i 31: stranica više ne tvrdi "same local network" ni "beyond reading"; kaže šta program radi.

Druga grupa (dijeljenje i ostalo), isto na `macos`:

- 08 Veza zauzima mjesto člana tek kad stigne njegov zapečaćeni Hello (ključevima te veze), u
  roku i u malom okviru; ponovljeni stari pozdrav više ne blokira pravog člana. Žica je ista:
  isprobano nova kopija s objavljenom 1.6.0 u oba smjera.
- 09 Kod se ne isprobava na više domaćina: ako ih više ima otvoren "Add device", pridruživanje
  stane i kaže to; domaćin koji je zatvorio "Add device" odmah ispada iz liste.
- 10 Pridruživanje se može otkazati (`sync::cancel_join`; Windows ga zove kad se zatvori prozor
  Devices) i ne upisuje grupu ako je u međuvremenu grupa napravljena, napuštena ili otkazano.
- 11 Ono što čeka u redu za slanje nosi broj grupe i odbacuje se ako se grupa promijenila ili je
  ta vrsta dijeljenja u međuvremenu isključena.
- 35 Lista računara se piše dok se stanje drži, pa dvije veze ne mogu pisati jedna preko druge.
- 37 Windows: skrolanje staje dok sljedeća traka i donji rub još staju u granicu.
- 22 Windows: za folder snimaka se ne može izabrati Skyshotov vlastiti folder (program ili
  postavke), jer se oni brišu pri uklanjanju.

Nije popravljeno, s razlogom:

- 41 Ponovljena objava može promijeniti zapamćenu adresu člana: pogrešan pokušaj spajanja, bez
  pristupa sadržaju (veza i dalje traži ključ grupe). Ostavljeno.
- 15 Ime `.saving` dok je dijalog otvoren je predvidivo: ostavljeno (privremeni fajl kopije sada
  ima vlastito ime).
- 21 Instalater gasi svaki `skyshot.exe`, i prenosivu kopiju koja možda snima: urađeno
  1. 12. 2026. (kopije se prvo zamole da se ugase, snimanje se završi i fajl ostane; vidi
  FEATURES.md, "The rest of Codex's review", nalaz 8). Nije isprobano s pravom instalacijom
  dok druga kopija snima.
- 40 Neuspjelo pisanje postavki se ne prijavljuje: traži da svaka izmjena postavki vraća uspjeh;
  ostavljeno za kasnije.

Za Mac sesiju: 12, 20, 24, 26, 27, 32, 33, Mac polovine od 18, 29, 38, 39, i `sync::cancel_join()`
kad se zatvori prozor Devices ili ode nazad s pridruživanja. Zajednički kod javi prije nego
što ga diraš.

Niski (30) i napomene (2), stanje na `macos`:

Popravljeno (Windows i zajednički kod):

- 43 Red ispod "Check for updates" kaže "Version X is available" kad je novija verzija poznata
  (`update::note_found`; Windows ga zove, Mac još treba).
- 45 Windows: Reset to defaults javi kad je neka uobičajena prečica zauzeta.
- 46 Windows: "Try it now" se vraća tek kad je njegovo hvatanje otvoreno pa zatvoreno.
- 49 Windows: znakovi koje Windows šalje u dvije polovine (emoji) u tekstualnoj oznaci.
- 51 Windows: tekst iz istorije se javlja kao kopiran samo ako jeste; inače lista ostaje otvorena.
- 54 Windows: crveni okvir ne ostaje ako se kontrola snimanja ne može napraviti.
- 55 Stranica kaže da Skyshot traži druge računare samo dok je prozor Devices otvoren.
- 56 Izgradnja za izdanje pada ako ikona i podaci o verziji ne uđu u program.
- 57 Build workflow: samo čitanje, bez sačuvanih vjerodajnica, `--locked`, i pokreće testove.
- 65 Istorija pri učitavanju prihvata samo vlastita imena slika i najviše 25 unosa. Isprobano.
- 66 Ista slika ili tekst koji stigne ponovo nosi ime računara s kojeg je zadnji put stigao.
- 67 Primljeni tekst se drži iste granice i nakon čitanja kao tekst.
- 73 `docs/SYNC.md` na vrhu kaže šta je stvarno u programu.

Nije popravljeno, s razlogom:

- 52 Zid monitora širi od 32.767 piksela: egzotično.
- 58 Upozorenje za `curve25519-dalek` važi samo za nightly kompajler s AVX-512; izgradnje su na
  stabilnom. Ostaje zapisano.
- 61 Putanja u naredbi za čišćenje: putanje su Skyshotove vlastite (Temp i Program Files).
- 62, 71 Instalater ne prijavljuje svaki neuspjeli sporedni korak; spora instalacija: uz 21.
- 69 Istorija kopiranog teksta se vodi i bez grupe: Zoran je 30. 11. 2026. odlučio da istorija
  ostaje uvijek uključena, bez prekidača, i da čuva 50 unosa umjesto 25 (urađeno). Tražio je i
  da se istorije usklade kad se računari spoje, tekst i slike: urađeno u zajedničkom kodu
  (`Have`, `Past`, `PastPicture`; vidi docs/SYNC.md i FEATURES.md), isprobano probnim kopijama.
  Uz to: ono što je obrisano s Clear all ne vraća se s drugih računara (pamti se kad je
  obrisano). Zoran je odlučio i da se prekidač kursora na Macu popravi da radi (nalaz 44), ne
  da se sakrije: to radi Mac sesija.
- 70 Prenosiva kopija se ažurira instaliranjem: tako je zamišljeno; čeka Zorana ako želi drugačije.
- 74 Porijeklo objavljenih datoteka: ide zajedno s 04 (potpisivanje).

Za Mac sesiju: 44, 47, 48, 50, 53, 59, 60, 63, 64, 68, 72, i Mac polovine od 43 (pozovi
`update::note_found`), 45, 46, 51.

## Gdje smo

- Objavljeno: **1.4.0** (Windows i Mac), s automatskim ažuriranjem. `main` je na 1.4.0.
- Na grani `macos`, još neobjavljeno (sve isprobano na oba sistema, osim gdje piše drugačije):
  - Save as PDF (⌘P / Ctrl+P)
  - Prozor Devices: grupa računara, pridruživanje kodom, pronalaženje u lokalnoj mreži
  - Dijeljenje kopiranog teksta između računara u grupi
  - Istorija kopiranja: zadnjih 25, Clear all, Option+Shift+V na Macu, Win+Alt+V na Windowsu,
    osvježava se dok je otvorena
  - "Ask where to save each file"; Cancel kod snimka briše snimak
  - Ispravke iz nezavisnog pregleda koda (Codex, 33 nalaza) na oba sistema
- Zoranove instalirane kopije: obje imaju sve s grane `macos` i međusobno se vide.

## Prije sljedeće objave (prijedlog: 1.5.0)

1. Zoran isproba na svoja dva računara ono što je ostalo neisprobano (vidi dolje).
2. Mac sesija podigne broj verzije, spoji `macos` u `main` i napravi nacrt izdanja s Mac
   aplikacijom; Windows sesija priloži Windows fajlove; Zoran potvrdi objavu u Windows
   razgovoru. (Isti postupak kao za 1.2.0, 1.3.0 i 1.4.0.)
3. Bilješke izdanja moraju jasno reći:
   - da Skyshot sada koristi lokalnu mrežu, i to samo kad je računar u grupi;
   - da istorija kopiranja čuva tekst na disku dok se ne očisti;
   - da će Mac tražiti dozvolu "Paste from Other Apps".
4. Stare 1.4.0 kopije se same ažuriraju na 1.5.0; to je prva prava provjera da ažuriranje
   prelazi i preko većih izmjena.

## Neisprobano (za Zorana, rukom)

Mac:
- prečica Option+Shift+V pritisnuta rukom, i Clear all klikom
- "Capture the cursor in screenshots"
- drugi monitor (overlay pokriva samo ekran na kojem je miš)
- scrolling capture u Chromeu i drugim programima (isproban u Safariju)
- mijenjanje prečica u panelu
- otvaranje Skyshot-mac.zip preuzetog s GitHuba ("Open Anyway"), najbolje na drugom Macu
- poruka "Saved part of the page" (treba stranica koja se mijenja dok se skrola)

Windows:
- prečica Win+Alt+V pritisnuta rukom, Clear all klikom, i Ctrl+V odmah poslije odabira stavke
  (fokus se vraća prozoru u kojem ste bili)
- klik mišem na PDF dugme (Ctrl+P je isproban), i PDF uz uključen "Ask where to save each file"
- snimak (MP4 i GIF) uz "Ask where to save each file" poslije ispravki iz pregleda koda: OK,
  Cancel, drugo ime, drugi disk
- kopiranje iz upravitelja lozinki (npr. Bitwarden, 1Password): ne smije otići na Mac ni u
  istoriju
- Devices na računaru koji ga nikad nije otvarao: Windows vatrozid pita jednom (dozvoliti za
  privatne mreže); Leave group pa ponovno pridruživanje
- instalacija na računaru bez Skyshota, i uklanjanje (Uninstall u panelu i u Windows
  Settings) s novim prozorom
- dva monitora s različitim skaliranjem (npr. 100 % i 150 %): panel, overlay, prozori
- ažuriranje 1.4.0 → 1.5.0 kad izađe (prvi pravi prelaz preko većih izmjena)

## Distribucija i potpis

Redoslijed koji preporučujem (Mac sesija, 29. 11.):

1. **Apple Developer nalog** (99 USD godišnje): potpis i "notarizacija", pa se Mac aplikacija
   otvara bez upozorenja kod svakoga. Najveća pojedinačna razlika za druge korisnike.
   - Uz to: izdanja i dalje potpisivati istim potpisnikom, inače stare kopije odbiju
     ažuriranje (prelazak s lokalnog certifikata na Developer ID treba jedno ručno
     ažuriranje; planirati unaprijed).
2. **Jednostavna stranica** + GitHub izdanja kao mjesto preuzimanja.
3. **winget** (Windows) i **Homebrew cask** (Mac): besplatno, tehnički korisnici tako
   instaliraju.
4. **Microsoft Store**: Zoran je 8. 12. odlučio da je ovo prvi korak (plaćena verzija);
   detalji pod "Potpis i distribucija na Windowsu".
5. **Mac App Store** na kraju, samo ako ima potražnje: traži sandbox, pa bi u toj verziji
   otpali scrolling capture (Accessibility), samostalno ažuriranje i instalacijski prozor;
   Apple pregleda svaku verziju.

## Nove mogućnosti (prijedlozi, po vrijednosti)

1. ~~OCR~~ i 2. ~~Pin~~: u radu, vidi vrh ovog dokumenta.
3. ~~Slike između računara~~: urađeno (kopirani screenshotovi, poseban prekidač). Snimljeni fajlovi i PDF se neće dijeliti (Zoranova odluka, 29. 11.).
4. **Rezanje videa**: odrezati početak i kraj prije spremanja.
5. **Automatsko zamućivanje** mailova, brojeva i sličnog teksta jednim klikom.

## Odluke koje čekaju Zorana

- Cilj: korisnici, ugled ili prihod? Od toga zavisi da li je Skyshot besplatan, besplatan
  s plaćenim dodacima (npr. dijeljenje slika, OCR) ili plaćen.
- Kada uzeti Apple Developer nalog.
- Šta od novih mogućnosti prvo.

## Poznata ograničenja

- Mac: overlay pokriva samo ekran na kojem je miš.
- Mac: bez Apple Developer naloga drugi moraju aplikaciju ručno odobriti.
- Dijeljenje radi samo u istoj lokalnoj mreži (bez servera, namjerno).
- Nakon testiranja iz `target/` na Macu, pokretanje pri prijavi zna "preći" na probnu kopiju;
  Mac sesija to provjerava i vraća nakon svake probe.

## Windows

Stanje (Windows sesija, 29. 11.): sve s grane `macos` radi na Windowsu i instalirano je na
Zoranovom PC-u. Isprobano automatski: pridruživanje i pogrešan kod, dva pridruživanja istim
kodom u isto vrijeme, 40 praznih veza i okvir od 2 GB, kopiranje teksta s čćžšđ i bez
vraćanja nazad, ažuriranje s lažnim izdanjem (dobar fajl, pogrešna verzija, pogrešan otisak,
zaključan fajl), istorija koja se osvježava dok je otvorena. Isprobano s Zoranom: PC ↔ Mac
veza i kopiranje u oba smjera, pravo ažuriranje 1.3.0 → 1.4.0.

Iz pregleda koda (Codex) na Windowsu je ostalo otvoreno:
- tačka 25 je urađena i na Windowsu ("Saved part of the page"; "copied" samo kad je stvarno
  kopirano)
- tačka 19: Windows overlay vraća pogrešno dug pristup memoriji prozora (rizik teoretski,
  nijedan postojeći put ga ne koristi; veća promjena koda)
- tačka 11: kad se tekst kopira na dva računara u istom trenutku, mogu završiti s različitim
  sadržajem (nema dogovorenog redoslijeda); prihvaćeno ograničenje
- tačka 16 djelimično: instalater zaustavlja pokrenuti Skyshot silom; ako baš tada snima,
  snimak se gubi (ažuriranje se ne nudi dok snimanje traje, pa je rijetko)

Potpis i distribucija na Windowsu (prijedlog):
- **Plavo upozorenje "Windows protected your PC"** nestaje samo s potpisanim programom. Dva
  puta: certifikat za potpisivanje koda (godišnja pretplata kod izdavača certifikata), ili
  Microsoftova usluga za potpisivanje (mjesečna pretplata). Cijene i uslove provjeriti na dan
  odluke; potpisivanje se može ugraditi u GitHub izgradnju, pa se ništa ne radi ručno.
- **Microsoft Store** (Zoranova odluka, 8. 12.: Store prvo, plaćena verzija, cijena oko
  2–3 USD, tačnu cijenu bira on). Dva puta, provjereno 8. 12. u Microsoftovim uputama:
  - **MSIX paket** (preporuka): Store ga sam potpisuje besplatno i sam ažurira, plaćanje i
    licencu vodi Store. Skyshotovo samoažuriranje u toj verziji mora biti isključeno
    (instalacijski folder je samo za čitanje), a pokretanje pri prijavi ide preko MSIX
    "StartupTask", ne preko registra.
  - **Obični instalater (.exe)**: Store ga NE potpisuje; instalater i programi moraju biti
    potpisani našim certifikatom (plaća se), instalater mora imati tihi način i stalnu
    adresu po verziji, a ažuriranja ne radi Store. Za plaćenu verziju lošiji put.
  - Nalog: Partner Center, za pojedince besplatan od 9. 2025; prijavu i provjeru
    identiteta radi Zoran sam.
- **winget**: isti uslov (tihi način instalacije) i stalna adresa instalatera po verziji, a
  GitHub izdanja to već jesu. Prijava je pull request u Microsoftov winget repozitorij.
- Redoslijed: 1) tihi način instalatera (treba za oba), 2) winget (besplatno), 3) potpis ili
  Microsoft Store, zavisno od Zoranove odluke o cilju.

Ideje koje je Zoran sačuvao (slike iz Shottra, 11 komada) su samo na Windows računaru, u
folderu `ideas/` u projektu, s opisom u `ideas/IDEAS.md`; namjerno nisu na GitHubu jer su
slike tuđe aplikacije. Najkraći put do najviše koristi od njih: isprekidane linije preko
ekrana i pomjeranje odabira tipkama, lupa s koordinatama i bojom (#hex), prečice "ponovi
zadnje područje" i "aktivni prozor", sličica snimka u uglu ekrana.
