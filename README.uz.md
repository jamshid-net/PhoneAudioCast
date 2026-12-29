<p align="center"><img src="assets/logo.png" width="128" alt="PhoneAudioCast"></p>

# PhoneAudioCast

[English](README.md) · [O'zbekcha](README.uz.md) · [Русский](README.ru.md)

Windows kompyuteringizni telefon uchun Bluetooth kolonkaga aylantiradi. iPhone yoki Android'da musiqa qo'yasiz, ovoz esa kompyuter nimaga ulangan bo'lsa, shundan chiqadi: o'z karnaylari, simli quloqchin, monitor yoki Bluetooth quloqchin.

- O'zi ulanadi. Aloqa uzilsa, kompyuter uyqudan uyg'onsa yoki Bluetooth o'chib yonsa, qayta ulanadi.
- Faqat "ulangan" demaydi, ovoz haqiqatan kelayotganini ko'rsatadi va jim qotib qolgan oqimni qayta ishga tushiradi.
- Soat yonida turadi. O'zbek, rus va ingliz tillarida.
- Bitta kichik fayl. Drayver, qo'shimcha dastur va administrator huquqi kerak emas: Bluetooth ishini Windows'ning o'zi bajaradi.

## Nima kerak

- Windows 10 (2004 yoki undan yangi) yoki Windows 11. Oddiy (x64) yoki ARM64 kompyuter.
- Bluetooth: kompyuterning o'zida yoki USB adapter. Windows o'zi o'rnatadigan drayver yetarli.

## Ishga tushirish

1. **Releases** sahifasidan `PhoneAudioCast-Setup-….exe` ni yuklab, ishga tushiring. Avval tilni so'raydi.
   Windows "protected your PC" desa, **More info > Run anyway** ni tanlang: ilova hali raqamli imzolanmagan.
2. Telefonni bir marta juftlang: **Settings > Bluetooth & devices > Add device > Bluetooth**.
3. Telefon bir necha soniyada o'zi ulanadi. Play'ni bosing.
   iPhone ovozni o'zidan chiqaraversa: Control Center > AirPlay belgisi > shu kompyuter.

`portable` fayllar o'rnatishsiz ishlaydi.

## Belgi

| Rangi | Ma'nosi |
|---|---|
| Kulrang | Ulanmagan: telefon yo'q, menyuda o'chirilgan yoki Bluetooth o'chiq |
| Ko'k | Telefon kutilmoqda yoki qayta ulanmoqda |
| Yashil | Ulangan |
| To'q sariq | Ulangan, lekin eshitilmaydi: chiqish yoki telefon ovozi o'chirilgan |

Belgini bossangiz, menyu ochiladi: telefonni yoqish/o'chirish, qayta ulash, til, Windows bilan ishga tushirish, jurnal.

> Telefonda "Disconnect" bossangiz, ilova yana ulanadi: Windows aloqa nega uzilganini aytmaydi. Uzib qo'yish uchun telefonni menyuda o'chiring.

## Ovoz qayerdan chiqadi

Windows'ning asosiy chiqishidan. Quloqchin ulasangiz yoki chiqishni almashtirsangiz, ovoz ham o'sha yerga o'tadi. Telefon chalayotganda Ovoz mikserida u ilova nomi bilan emas, **"… (… A2DP SNK)"** nomi bilan ko'rinadi, chunki uni Windows audio xizmati chaladi.

## Muammolar

| Nima ko'rinadi | Nima qilish kerak |
|---|---|
| "Juftlangan telefon topilmadi" | Telefonni juftlang. Juftlangan bo'lsa, ikkala tomondan o'chirib, qayta juftlang. |
| "adapter topilmadi" | Kompyuterda Bluetooth yo'q yoki drayveri o'rnatilmagan (Windows Update'ni tekshiring). |
| Ulangan, "telefon ovoz yubormayapti" | Telefon boshqa joyda chalyapti. Chiqish sifatida shu kompyuterni tanlab, Play'ni bosing. Bo'lmasa **Qayta ulash**, keyin yana Play. |
| Ulangan, "jim yoki pauzada", musiqa esa chalinyapti | Windows'ning ma'lum xatosi. Ilova oqimni qayta ishga tushirishga urinaveradi. Yordam bermasa: **Qayta ulash**. |
| Belgi to'q sariq | **Ovoz mikseri**ni ochib, chiqish va "… A2DP SNK" ovozini yoqing. |
| Doim "Kutilmoqda" | Telefon uzoqda, band yoki Bluetooth'i o'chiq. Ilova ko'pi bilan har 30 soniyada qayta urinadi. |
| Ovoz uzilib-uzilib chiqadi | Bitta adapter ham telefondan qabul qilib, ham Bluetooth quloqchinga yuborayotgan bo'lishi mumkin. Simli quloqchin bilan solishtiring. |
| Windows "N" nashri | Media Feature Pack'ni o'rnating. |

Jurnalda (**Jurnalni ochish**) telefon nomi va Bluetooth manzili bor, birovga yuborishdan oldin shuni hisobga oling.

Ilovani o'zingiz yig'ish: [README.md, Building](README.md#building).
