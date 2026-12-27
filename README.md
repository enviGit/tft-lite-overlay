# TFT Lite Overlay

Lekka nakładka do TFT w Ruście (egui), bez Overwolfa i WebView. W spoczynku nic nie odświeża i niczego nie skanuje.

## Uruchomienie

1. Pobierz `tft-lite-overlay-x64` z [Releases](https://github.com/enviGit/tft-lite-overlay/releases) albo z ostatniego przebiegu w [Actions](https://github.com/enviGit/tft-lite-overlay/actions) (wymaga zalogowania).
2. Rozpakuj i uruchom `tft-lite-overlay.exe`. Plik nie jest podpisany, więc SmartScreen może pokazać ostrzeżenie.
3. W grze ustaw tryb **Bez ramek**.

| Skrót | Działanie |
|---|---|
| F7 | pokaż / ukryj |
| F8 | klik przechodzi przez okno (włącz / wyłącz) |
| F9 | odczytaj trzy augmenty z ekranu i pokaż ich oceny |
| F10 | odczytaj traity i sklep (domyślnie wyłączone) |

Okno przesuwasz za górny pasek. Nie zasłaniaj nim odczytywanego obszaru. OCR korzysta z języków zainstalowanych w Windows, a nazwy działają po angielsku i po polsku.

## Oceny augmentów

W repo jest tylko próbka ocen Ranked z [PivotTFT](https://www.pivottft.com/augments/), bo regulamin strony nie pozwala kopiować całej listy. Dla Double Up nie ma wiarygodnego źródła, więc lista startuje pusta. Prawy klik na augmencie ustawia własną ocenę, osobno dla każdego trybu. Oceny i opcje trafiają do `%APPDATA%\tft-lite-overlay\user.json`.

Kompozycje, pozycje i tempo pochodzą z [BunnyMuffins](https://bunnymuffins.lol/meta/) (patch 19.2b). Plik `data/set19.json` obok `.exe` ma pierwszeństwo przed danymi wbudowanymi, więc aktualizacja nie wymaga kompilacji.

## Zasady Riotu

- Aplikacja nie czyta pamięci gry, nie wstrzykuje kodu, nie symuluje wejścia i nie używa LCU ani Live Client API. Robi zwykły zrzut fragmentu ekranu po naciśnięciu klawisza.
- [Zasady TFT](https://developer.riotgames.com/docs/tft) dopuszczają statyczne dane znane przed meczem, a zabraniają podpowiedzi reagujących na przebieg gry i śledzenia przeciwników.
- F9 pokazuje statyczne oceny, ale wybiera je na podstawie ekranu, więc to szara strefa. F10 jest bliżej zakazu, dlatego trzeba je włączyć samemu.
- Riot nie prowadzi listy bezpiecznych aplikacji. Używasz na własne ryzyko.

TFT Lite Overlay isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
