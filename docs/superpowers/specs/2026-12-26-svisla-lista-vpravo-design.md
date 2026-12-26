# Svislá lišta vpravo

Stav: schváleno 26. 12. 2026. Navazuje na verzi 0.6.102, krok 2 z plánu forku.

## Proč

Uživatel má monitor 3440×1440 a chce lištu na pravém okraji. Ubere tak ze šířky, které je dost, a ne z výšky.

## Cíle

- Lišta stojí vpravo a vypadá jako vybraná varianta B (vykreslená z upstream #335).
- Zůstanou všechny dnešní ostrůvky: disk, paměť, procesor, stav, pilulka, aplikace, limity AI.
- Stavový ostrůvek ukazuje i zkratku jazyka klávesnice, klik otevře nabídku.
- Win+Space ukáže jazyky v pilulce pod sebou.
- Tlačítko plochy je úplně dole v rohu a funguje i při hodu myší do rohu.
- Panely se otevírají doleva, do středu obrazovky. Maximalizovaná okna končí u lišty.
- Vše je česky. Strany Dole, Nahoře, Vlevo a Vpravo jdou přepnout v nastavení.

## Co to není

Žádné další ladění vzhledu, sklo za lištou ani GPU. To je krok 3.

## Co se nesmí stát

- Vodorovná lišta se změní nebo přestane fungovat.
- Vrátí se opravená chyba: lišta zmizí při zobrazení plochy nad hrou.
- Zůstane zabrané místo po liště, která už tam není.

## Přístupy

| | Přínos | Cena |
|---|---|---|
| **#335, varianta B (vybral uživatel)** | užší, jednotné kroužky, vlastní testy | 24 konfliktů v 11 souborech |
| #422, varianta A | menší zásah do kódu | širší, méně jednotná |

## Řešení

- Sloučit #335 s autorstvím. Zachovat vše z 0.6.x i naše změny.
- Tlačítko plochy, které #335 nezná, přenést na osu lišty: na svislé je dole, na vodorovné zůstává vpravo.
- Jazyk klávesnice doplnit do svislého stavového ostrůvku a pilulky.
- Chybějící překlady doplnit do všech jazyků.
- Verze 0.6.103. Po instalaci nastavit `edge = "right"`.

## Ověření

- Testy, `fmt` a `clippy` na GitHubu. Testy rozložení pro všechny čtyři strany, i s tlačítkem plochy.
- Obrázky: svislá i vodorovná lišta, domovský panel, Start a rychlá nastavení, tmavě i světle, česky.
- Na počítači uživatele: maximalizované okno, zobrazení plochy se hrou na pozadí, hra v popředí, tvrdé ukončení, přepnutí zpět dolů.

## Rozhodnutí autora návrhu, ne uživatele

Panely vyrůstají z ostrůvku jako dnes. Tlačítko plochy v dolním rohu. Číslo verze.
