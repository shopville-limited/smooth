# Ukazatel grafické karty, spojené ukazatele, větší ikony

Stav: schváleno 26. 12. 2026. Varianty vybral uživatel podle obrázků 26. 12. 2026: 2A, 3A, 3B.

## Záměr
Vidět vytížení grafické karty stejně jako procesor, mít ukazatele počítače pohromadě a lépe vidět ikony aplikací.

## Co se změní
- **Grafická karta (2A):** nový ostrůvek pod procesorem, kroužek a vytížení v procentech. Kliknutí otevře panel s grafem a obsazenou pamětí karty. Výchozí je jen vytížení.
- **Spojené ukazatele (3A):** disk, paměť, procesor a grafická karta v jedné bublině, pokud jsou v pořadí vedle sebe. Každý má dál vlastní kliknutí, panel, popisek a jde přetáhnout. Volba v nastavení, části Ostrůvky; ve výchozím stavu vypnutá.
- **Větší ikony (3B):** velikost 31 v nastavení uživatele, výchozí hodnota programu zůstává 26.
- **Doladění podle obrázku:** ikona se nesmí dotýkat značky otevřené aplikace; mezery ve spojené bublině menší než mezi samostatnými; procenta všude ve stejném tvaru.
- Texty ve všech jazycích.

## Co se nemění
Sklo za lištou, průhlednost, vzhled ostatních ostrůvků. Taktování procesoru z #594 se nezapíná.

## Přístupy
- **Grafická karta:** převzít #594 (vybráno, hotové měření i panel), nebo psát vlastní (víc práce, stejný výsledek).
- **Spojení:** kreslit společný podklad pod sousední ostrůvky (vybráno, klikání, přetahování a panely zůstanou beze změny), nebo jeden nový ostrůvek (všechno zmíněné by se muselo psát znovu).

## Omezení
Měření grafické karty běží jen tehdy, když ho něco zobrazuje. Bez grafické karty nebo čítačů Windows ukáže 0 % a program nespadne.

## Ověření
Testy a obrázky na GitHubu. Na počítači: hodnota proti Správci úloh, zátěž samotného Smooth, zobrazení plochy se spuštěnou hrou, maximalizované okno. Verze 0.6.106, obsahuje i 0.6.105.
