<p align="center"><img src="crates/rf-app/assets/moonfiles-wordmark.svg" width="420" alt="MoonFiles"></p>

<p align="center">A file manager for Windows, written in Rust, drawn on the graphics card. Part of FoolMoon.<br>
<a href="#türkçe">Türkçe</a></p>

## What it does

- **Folders open at once.** A folder of 100 000 files is read and sorted off the interface thread; scrolling never waits for a disk.
- **Archives are folders.** zip, 7z, rar, tar, iso: open them, look inside, copy out of them.
- **Peek.** Space on a file shows it: pictures, video, sound, PDF, text and code, Markdown, fonts, e-mail, 3D models.
- **Earlier versions of your files.** In the folders you choose, every file you change is kept as it was before, thinner the older it
  gets, within 2 GB on your own disk. Properties > Earlier versions brings one back or puts a copy beside it.
- **Makes a file fit.** Right click > Make smaller > WhatsApp (16 MB), Discord (10 MB), e-mail or any size: a video, photo, sound or PDF comes
  out as good as that size allows, beside the original, and is on the clipboard to be pasted.
- **Turns files into what you need.** PDF into Word with its tables, columns and pictures; Word into PDF as Word or LibreOffice prints it, whichever you
  have; a logo into SVG; pictures, video, sound, tables and archives into one another. All on your PC, nothing is uploaded.
- **Search** over all drives from its own index. FoolMoon's launcher asks the same index, so nothing is indexed twice.
- **Its settings are in FoolMoon too**: Settings > Apps changes them from there, at once while it runs and at its next start otherwise.
- **Where the space goes.** A map of a drive, and the duplicates on it.
- **Send to the next PC** over the local network, encrypted, without a cloud.
- **One mouse and keyboard for two PCs.** With FoolMoon beside it: put the other PC where it stands on your desk, push the pointer over that
  edge, and it goes on over there with everything you type. Both PCs have to allow it, once.
- **Your phone beside your PC.** [Moon Bridge](android/README.md), the Android app: its notifications in FoolMoon's notch, answered from there;
  files and the clipboard both ways; the phone as a touchpad, a sound wheel and a slide clicker; new photos come over by themselves, and Moon does on the PC
  what you say to the phone. Paired once with a code and six digits, encrypted,
  no account.
- **A Dock**, if you want one in place of the taskbar: one bar or separate capsules, with their own icons
  or line icons, and in liquid glass when the shared look is. Off until you turn it on.

## With the other FoolMoon apps

It wears the look chosen in FoolMoon (material, stone, accent) the moment it changes, opens what the launcher finds, and is updated from
FoolMoon's Apps page. Without FoolMoon it has its own themes and works the same; it never asks the internet for anything by itself.

## Install

From FoolMoon → Apps, or with the installer from [Releases](https://github.com/zaorenn/moonfiles/releases). It installs for you alone, asks
for no administrator, and gives everything in Windows back when you remove it.

## Build

Windows 10 or later, Rust (MSVC), Node for the packaging scripts.

```powershell
cargo build --release -p rf-door -p rf-body -p rf-dialog -p rf-shellguard -p rf-elevate
node scripts/payload.mjs target/release dist/moonfiles
node crates/foolmoon-core/kit/pack.mjs dist/moonfiles dist/out
```

`moonfiles.exe` and `peek.exe` are small doors (`crates/rf-door`) into one library (`crates/rf-body`), so the code is on the disk and in memory
once. The windows can be drawn into files without showing them: `MOONFILES_PICTURES=<folder> cargo test -p rf-app --lib pictures -- --ignored`.

New versions of rustyfiles come in through `scripts/rebrand.mjs`, which says how at its top.

## Licence

[AGPL-3.0-or-later](LICENSE), with the additional terms in [NOTICE](NOTICE): use it, change it and pass it on, also for money, but give the
source of what you pass on or run for others under the same licence, say in it that it is based on MoonFiles by zaorenn, mark what you changed,
and give it a name and a logo of your own.

MoonFiles grows out of [rustyfiles](https://github.com/gelenmedya/rustyfiles) by Özer Güzel (gelenmedya), MIT; the
copyright of that work stays with its author. The libraries it is built from, with their licences, are in `THIRD-PARTY-NOTICES.txt` beside the
installed program.

---

## Türkçe

Windows için, Rust ile yazılmış, ekran kartıyla çizilen bir dosya yöneticisi. FoolMoon'un parçası.

- **Klasörler anında açılır.** 100 000 dosyalı bir klasör arayüzü bekletmeden okunur ve sıralanır.
- **Arşivler klasördür.** zip, 7z, rar, tar, iso: aç, içine bak, içinden kopyala.
- **Peek.** Dosyanın üstünde boşluk tuşu onu gösterir: resim, video, ses, PDF, metin ve kod, Markdown, yazı tipi, e-posta, 3B model.
- **Ayarları FoolMoon'da da var**: Ayarlar > Uygulamalar'dan değişir; uygulama açıksa hemen, kapalıysa bir sonraki açılışında uygulanır.
- **Dosyalarının eski hâlleri.** Seçtiğin klasörlerde değiştirdiğin her dosyanın önceki hâli, eskidikçe seyrelerek, diskinde en
  çok 2 GB içinde saklanır. Özellikler > Eski hâller birini geri getirir ya da yanına kopyasını koyar.
- **Dosyayı sığdırır.** Sağ tık > Boyutu küçült > WhatsApp (16 MB), Discord (10 MB), e-posta ya da istediğin boyut: video, fotoğraf, ses ya da
  PDF o boyuta sığan en iyi kalitede aslının yanına çıkar ve yapıştırılmaya hazır olarak panoya kopyalanır.
- **Dosyayı ihtiyacın olana çevirir.** PDF'i tabloları, sütunları ve resimleriyle Word'e; Word'ü, hangisi varsa Word ya da LibreOffice'in yazdırdığı
  hâliyle PDF'e; logoyu SVG'ye; resim, video, ses, tablo ve arşivleri birbirine. Hepsi senin bilgisayarında, hiçbir şey yüklenmez.
- **Arama** bütün sürücülerde, kendi dizininden. FoolMoon'un arama çubuğu da aynı dizine sorar; hiçbir şey iki kez dizinlenmez.
- **Yer nereye gitti?** Sürücünün haritası ve içindeki kopyalar.
- **Yandaki bilgisayara gönder**: yerel ağdan, şifreli, bulutsuz.
- **İki bilgisayara tek fare ve klavye.** Yanında FoolMoon varsa: diğer bilgisayarı masandaki yerine koy, işaretçiyi o kenardan it; yazdığın
  her şeyle birlikte orada devam eder. İki bilgisayarın da bir kere izin vermesi gerekir.
- **Telefonun bilgisayarının yanında.** Android uygulaması [Ay Köprüsü](android/README.md): bildirimleri FoolMoon'un çentiğinde görünür, oradan
  cevaplanır; dosyalar ve pano iki yöne gider; telefon dokunmatik yüzey, ses tekerleği ve slayt kumandası olur; yeni fotoğraflar kendiliğinden gelir,
  telefona söylediğinizi Moon bilgisayarda yapar. Bir kere kod ve altı rakamla
  eşleşir; şifreli, hesapsız.
- İstersen görev çubuğunun yerine **Dock**: tek çubuk ya da ayrı kapsüller, kendi simgeleriyle ya da çizgi
  simgelerle; ortak görünüm likit camsa o da camdandır. Sen açana kadar kapalıdır.

FoolMoon'da seçtiğin görünümü (malzeme, taş, vurgu) değiştiği anda giyer, arama çubuğunun bulduğunu açar, FoolMoon'un Uygulamalar sayfasından
güncellenir. FoolMoon olmadan da kendi temalarıyla aynı şekilde çalışır; kendiliğinden internete hiçbir şey sormaz.

**Kurulum:** FoolMoon → Uygulamalar ya da [Releases](https://github.com/zaorenn/moonfiles/releases) sayfasındaki kurucu. Yalnızca senin için
kurulur, yönetici istemez; kaldırınca Windows'ta değiştirdiği her şeyi geri verir.

**Lisans:** AGPL-3.0-or-later ve [NOTICE](NOTICE) dosyasındaki ek şartlar: kullanabilir, değiştirebilir ve dağıtabilirsin; dağıttığının kaynağını
aynı lisansla verir, MoonFiles üzerine kurulu olduğunu yazar, değiştirdiğini belirtir ve kendi adını ve logonu kullanırsın.

MoonFiles, Özer Güzel'in [rustyfiles](https://github.com/gelenmedya/rustyfiles) projesi (MIT) üzerine kuruludur; o işin telif hakkı
kendisinindir. Kullanılan kitaplıklar ve lisansları kurulu programın yanındaki `THIRD-PARTY-NOTICES.txt` dosyasındadır.
