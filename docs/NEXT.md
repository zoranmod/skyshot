# Skyshot: sljedeći koraci

Zajednička lista za Zorana i obje sesije (Mac i Windows). Pisana na bosanskom jer je podsjetnik
za vlasnika; tekst u samom programu ostaje engleski. Svaka sesija dopisuje svoj dio i briše ono
što je urađeno. Zadnja izmjena: 29. 11. 2026.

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
- (Windows sesija dopisuje)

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
4. **Microsoft Store**: prima i obične Windows programe i potpisuje ih, pa nestaje plavo
   upozorenje. Uslove registracije provjeriti na dan prijave.
5. **Mac App Store** na kraju, samo ako ima potražnje: traži sandbox, pa bi u toj verziji
   otpali scrolling capture (Accessibility), samostalno ažuriranje i instalacijski prozor;
   Apple pregleda svaku verziju.

## Nove mogućnosti (prijedlozi, po vrijednosti)

1. **OCR**: označiš dio ekrana, tekst ide u međuspremnik (oba sistema imaju ugrađeno
   prepoznavanje teksta).
2. **Pin**: screenshot pluta iznad prozora dok radiš.
3. **Slike između računara** (faza 3 iz docs/SYNC.md): screenshot s PC-a odmah stigne na Mac.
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

(Windows sesija dopisuje: šta zna o stanju, neisprobanom i sljedećim koracima na Windowsu.)
