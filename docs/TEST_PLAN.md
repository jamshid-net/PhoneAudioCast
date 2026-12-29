# Sinov rejasi

Har bir kompyuterda: ilovani o'rnating, telefonni juftlang, keyin jadvaldagi qadamlarni bajaring. Muammo chiqsa, menyudagi **Jurnalni ochish** orqali jurnalni oling va qaysi qadam ekanini yozing.

"Sinalgan" = Windows 11 x64, Realtek USB/ichki adapter, iPhone, Bluetooth quloqchin (2026-12-29).

## Asosiy

| # | Qadam | Kutiladi | Holat |
|---|---|---|---|
| 1 | O'rnatish: uz, ru, en | Til so'raladi, ilova shu tilda ochiladi | Sinalgan |
| 2 | Telefon juftlangan, ilova ishga tushdi | Bir necha soniyada "Ulangan", belgi yashil | Sinalgan |
| 3 | Telefonda Play (chiqish: shu kompyuter) | Ovoz chiqadi, menyuda "eshitilyapti" | Sinalgan |
| 4 | 20 soniya pauza, yana Play | Ovoz qaytadi | Sinalgan |
| 5 | Menyuda telefonni o'chirish va yoqish | Uziladi, keyin o'zi ulanadi | Sinalgan |
| 6 | Tilni menyudan almashtirish | Menyu darhol yangi tilda | Sinalgan |
| 7 | Ilovani o'chirish (uninstall) | Fayl, avtostart va sozlamalar qolmaydi | Sinalgan |

## Turli qurilmalar

| # | Qadam | Kutiladi | Holat |
|---|---|---|---|
| 8 | Bluetooth'i o'zida bor noutbuk yoki kompyuter | 2-4 qadamlar ishlaydi | |
| 9 | Kompyuterning o'z karnayi | Ovoz karnaydan chiqadi | |
| 10 | Musiqa paytida simli quloqchinni ulash | Ovoz 10 soniya ichida quloqchinga o'tadi. iPhone pauza bo'lsa, Play'ni bosing | Mantig'i unit testda |
| 11 | Musiqa paytida simli quloqchinni sug'urish | Ovoz karnayga qaytadi | Mantig'i unit testda |
| 12 | Android telefon | 2-4 qadamlar ishlaydi | |
| 13 | Windows 10 | 1-4 qadamlar ishlaydi | |
| 14 | ARM64 kompyuter | 1-4 qadamlar ishlaydi | O'rnatish GitHub Actions'da sinaladi, Bluetooth yo'q |
| 15 | Bluetooth'siz kompyuter | Menyuda "adapter topilmadi", ilova yopilib ketmaydi | |
| 16 | Hech qanday telefon juftlanmagan | "Telefonni juftlang" bildirishnomasi, bosilsa Bluetooth sozlamalari ochiladi | |

## Tiklanish

| # | Qadam | Kutiladi | Holat |
|---|---|---|---|
| 17 | Kompyuterni uxlatib, uyg'otish | Bir necha soniyada qayta ulanadi | Faqat simulyatsiya |
| 18 | Telefonda Bluetooth'ni o'chirib, 1 daqiqadan keyin yoqish | Ko'pi bilan 30 soniyada ulanadi | |
| 19 | Windows'da Bluetooth'ni o'chirib yoqish | Belgi kulrang, keyin o'zi ulanadi | |
| 20 | USB adapterni sug'urib, qayta ulash | "adapter topilmadi", keyin o'zi ulanadi | |
| 21 | Kompyuterni qayta yoqish (avtostart yoqilgan) | Ilova o'zi ishga tushadi va ulanadi | |
| 22 | Ovoz mikserida "… A2DP SNK" ovozini o'chirish | Belgi to'q sariq, ilova ovozni o'zi yoqmaydi | |

17-21 qadamlardan keyin telefonda Play'ni yana bosing: iPhone uzilganda musiqani pauza qiladi.
