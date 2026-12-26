# Vlastní fork Smooth: základ a jazyk klávesnice

Stav: schváleno 26. 12. 2026. Vychází z upstream `f8599a8` (verze 0.6.0).

## Proč

Smooth se líbí, ale chybí svislá lišta, tlačítko plochy a přepínání jazyka klávesnice, a vzhled má jít víc doladit.
Tlačítko plochy a čeština už v 0.6.0 jsou, takže je stačí zapnout, ne stavět.

## Celý plán

1. **Základ a jazyk klávesnice** (tento dokument)
2. Svislá lišta vlevo a vpravo: vyjít z #422, doplnit z #335
3. Ladění vzhledu, sklo za lištou (#557), ostrůvek GPU (#594)

Kroky 2 a 3 dostanou vlastní návrh. Další krok začne, až si uživatel předchozí vyzkouší.

## Cíle kroku 1

- Vlastní sestavení nahradí nainstalované 0.5.0 a zachová nastavení, včetně vypnuté historie schránky.
- Rozhraní je česky a tlačítko plochy je na liště.
- Při více klávesnicích ukazuje stavový ostrůvek zkratku jazyka. Klik otevře nabídku.
- Win+Space ukáže jazyky v pilulce a přepne po puštění Win, se Shiftem pozpátku.
- Alt+Shift přepíná hned, pokud ve Windows není nastavená jiná zkratka.
- Fork nikdy nenabídne aktualizaci z původního repozitáře.

## Co to není

- Žádná svislá lišta ani změny vzhledu.
- Žádné přejmenování programu: název, složka i nastavení zůstávají `Smooth`.
- Žádné posílání změn do původního projektu.

## Co se nesmí stát

- Uživatel zůstane bez taskbaru. Zkouší se nejdřív s `--try`; `--restore` musí fungovat.
- V klidu něco běží. Jazyk se zjišťuje jen při změně okna a po přepnutí.

## Přístupy

| | Přínos | Cena |
|---|---|---|
| **Převzít #558 a upravit (vybráno uživatelem)** | hotové, s testy | konflikty v 6 souborech |
| Napsat znovu | vše podle sebe | víc práce, hůř se přebírají novinky |

## Řešení

- **Fork:** `shopville-limited/smooth`, veřejný. Původní projekt je remote `upstream`.
- **Aktualizace:** `REPO` v `crates/core/src/release.rs` ukazuje na fork; upraví se i testy.
- **Verze:** tříčíselná (jiné program neumí), od `0.6.101`, aby šla odlišit od původních.
- **Jazyk klávesnice:** sloučit #558 včetně commitů z #265, aby zůstalo autorství. Doplnit český text a texty v ostatních
  jazycích, které vyžaduje test překladů.
- **Nástroje:** Rust a Visual Studio C++ Build Tools. Na C: je volných asi 29 GB.
- **Sestavení:** lokálně. Vydání na GitHubu až na výslovné přání.

## Ověření

- `cargo fmt`, `cargo clippy`, `cargo test` projdou.
- Obrázky z `--render`: tmavý a světlý vzhled, česky.
- S `--try` zkontrolovat ukazatel a nabídku. Win+Space a Alt+Shift jdou vyzkoušet jen v plné verzi, protože `--try` klávesy nebere.
- Po `taskkill /F` se vrátí taskbar.

## Rozhodnutí autora návrhu, ne uživatele

Účet a veřejnost forku, číslování verzí, umístění pracovní složky, zachovaný název, commity pod noreply adresou GitHubu.

## Na staviteli

Jak přesně vyřešit konflikty a kam ve stavovém ostrůvku ukazatel umístit.
