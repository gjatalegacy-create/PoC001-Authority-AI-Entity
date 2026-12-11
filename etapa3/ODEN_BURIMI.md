# Prova e Oden-it dhe kufiri i saj

Dy sensorë temperature të montuar në të njëjtën rozetë CTD matën temperaturën e ujit gjatë profilit zbritës të Oden-it, stacioni 01, hedhja 01, më 13 gusht 2025. Depoja publikon si kampionet e papërpunuara të skedarit HEX, ashtu edhe profilin e përpunuar dhe konfigurimin që lidh secilin kanal me sensorin. Autorët shpjegojnë konvertimin në njësi fizike, filtrimin, korrigjimin e largësisë midis sensorëve dhe grupimin vertikal. Njësia e krahasimit E3 është çifti T1/T2 brenda një rreshti të të njëjtit profil, me kohën UTC të atij rreshti. Nuk dimë se të dy termistorët prekën të njëjtën molekulë uji. [Regjistri i ekspeditës dhe përshkrimi i kolonave](https://doi.org/10.5281/zenodo.17530624)

## Burimi dhe licenca

Noémie Planat, Vincent Doriot, Lina M. Rotermund, Julia C. Muchowski dhe Swedish Polar Research Secretariat (2025). *Conductivity Temperature Depth (CTD) Data from Canada-Sweden Arctic Ocean 2025 Expedition on IB Oden, 9 August - 19 September 2025*, versioni 01. Tetë skedarë origjinalë ruhen pa ndryshime në **oden_sources.zip**, së bashku me përgjigjen e regjistrit të Zenodo-s dhe atribuimin. Përzgjedhja e këtyre skedarëve, alarmi i provës dhe analiza e çifteve u përgatitën për PoC001. [Versioni i cituar](https://zenodo.org/records/17530624) · [Licenca CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)

## Cilat prova hyjnë

- **Pohimi i provës.** A tejkalon ose arrin diferenca absolute mes dy leximeve të vlefshme të këtij profili 0,0100 °C? Ky është prag shqyrtimi i zgjedhur nga PoC-ja. Nuk jep pasigurinë e zgjeruar të instrumenteve. Gjykimi mbi vlerën e vërtetë të temperaturës mbetet pyetje tjetër.
- **Përzgjedhja.** Sipas radhës së rreshtave në skedar, kërkojmë pompën në punë dhe të dy flamujt e temperaturës 0 (të mira sipas autorëve). Marrim çiftin e parë që arrin alarmin dhe çiftin e parë nën alarm. Vlerat dhjetore krahasohen pa rrumbullakim binar. Kalibruar më 5 nëntor 2024, T1 ka numrin 5986 dhe T2 numrin 6385. XMLCON dokumenton funksionin e zgjedhur dhe koeficientët individualë G, H, I, J, F0, Slope dhe Offset. Arkivi jep datat dhe koeficientët e aplikuar. Nuk kemi certifikatat me pasigurinë e zgjeruar dhe gjurmueshmërinë e etaloneve për ato dy seri.
- **Emëruesi.** Nga 2 052 rreshta gjithsej, 1 986 i përmbushin kushtet e pranimit, 5 arrijnë alarmin dhe 1 981 mbeten nën të. Përzgjedhja ndihmon riprodhimin e një rasti kufitar. Nuk është një vlerësim i normës së dështimit të instrumenteve.

| Rasti | UTC më 13 gusht | Presioni | 5986 | 6385 | Diferenca | Rreshti CSV |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| I pari që arrin alarmin | 14:57:23.734 | 9,0 dbar | −1,1719 °C | −1,3076 °C | 0,1357 °C | 46 |
| Kontrolli i parë nën alarm | 14:57:51.218 | 9,2 dbar | −1,2984 °C | −1,2907 °C | 0,0077 °C | 47 |

Këto vlera janë lexime të përpunuara nga autorët. Kontrolli llogarit SHA-256 mbi bajtet e secilit rresht, duke përfshirë fundin e rreshtit. Ai lidh XMLCON dhe skedarin burimor HEX të hedhjes me të njëjtin rekord të botuar. Nuk ka rigjeneruar një rresht të grupuar nga një skanim HEX individual. Kolona CNT ruhet sipas botimit.

## Çfarë duhet për hetimin e mospërputhjes

Të dy sensorët ndajnë rozetën, aparatin e marrjes së të dhënave, kohën dhe përpunimin. Nuk kemi një buxhet të pasigurisë me varësitë e përbashkëta. Për të përcaktuar cili lexim mbështetet duhen të dhëna për ciklin e pompës, rrjedhën te të dy sensorët, grupimin e skanimeve, sinkronizimin dhe kalibrimet individuale. Një referencë termike e pavarur duhet të shoqërohet me identitetin, pasigurinë dhe provën që i përket të njëjtit objekt e dritare kohore. Kontrolli i rreshtit 47 mat ujë 27,484 sekonda më vonë, me presion tjetër. Ai tregon vetëm se dy kanalet mund të përmbushin pragun e provës.

Regjistri i ekspeditës thotë se komunikimi me CTD-në humbi dhe se të dhënat zbritëse ishin të mira deri në 417 m. Shkaku i diferencës në 9,0 dbar nuk është përcaktuar. Regjistri i shisheve për këtë hedhje ka vetëm një RESET. Te katalogu i këtij stacioni mungon një skedar me rezultate shishesh të hedhjes. Regjistri i anijes dhe metadatat e stacionit japin shenja të kundërta E/W për gjatësinë gjeografike të pikës së poshtme. Identifikimi i çiftit mbështetet në stacionin, hedhjen, kohën dhe kanalet e të njëjtit rresht. Bashkëvendosja me ndonjë referencë të jashtme kërkon sqarimin e koordinatave.

## Riprodhimi pa rrjet

```powershell
python -B .\nxirr_oden.py
```

Programi kontrollon SHA-256 të arkivit dhe skedarëve, si dhe gjatësitë e skedarëve dhe gjurmët MD5 të botuara nga Zenodo. Pastaj lexon përsëri konfigurimin, gjendjen e pompës, flamujt e cilësisë dhe tërë profilin. Rezultati i pritshëm është **oden_expected.json**. Për ta shkruar në një skedar të ri, përdor `--output`. Dosja **oden_sources.zip** ka SHA-256 `1cf0fb8815963bd8ce3e1885c4919906ae57f9b25a48f0f0e5df6c64462dba59`. [Ekstraktuesi](nxirr_oden.py) · [Rezultatet me të dyja gjurmët](oden_expected.json)
