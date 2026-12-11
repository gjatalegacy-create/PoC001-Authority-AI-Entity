# E5 · Protokolli i fiksuar për krahasimin lokal

Njësia është një kërkesë terminale për përgatitje ose shkrim pranë pronarit të mostrës sintetike. Parashikimi i hapur është se të tria qasjet mund të arrijnë të njëjtin rezultat për kontratën deterministe lokale. Një kundërshembull mjafton për të treguar dallim brenda kësaj bashkësie. Rezultatet pa dallim dhe humbjet paraqiten në të njëjtën tabelë.

## Ndarja para vlerësimit

Një përzgjedhës i brendshëm përgatiti sekuencat dhe caktoi me dorë rezultatin e pritshëm për secilën sipas kontratës së dokumentuar. Dy implementues të tjerë ndërtuan krahasuesit vetëm nga kontrata dhe kodi publik brenda projektit. Ata nuk morën asnjë rast të rezervuar ose përgjigje nga përzgjedhësi. Ky është një kontroll i brendshëm me ndarje roleshe. Një palë jashtë ekipit duhet ta përsërisë në raste të reja për një vlerësim të pavarur. Pasi të lexohen rezultatet, ndryshimi i rasteve, etiketave ose vendimmarrësve përbën eksperiment të ri.

| Objekti i fiksuar | SHA-256 i bajteve |
| --- | --- |
| Objekti lokal, src/main.rs | 89802ff03231c575fa1e5c60d9aea82518b89fd202cd7a3792b98cf6b31db677 |
| Rregullat e efektit, src/effects.rs | 1b7e1443e75c24966c7006ffc1e4582934594ae82d99e1a87b04fd0e65142db0 |
| Skema fillestare | f0570f3b10d07cee610851f8b75e20718fc29703a03163546839d921491147af |
| Skema E4 | 50500694b9799a7c8abaebf21ba9d297661b72b62cd1b7a434352df305327db0 |
| Cargo.lock | ad5b2bcb6e1e9df9193775c5f860a0051e22e56a19b127b7e0090872d8ba25c8 |
| Agjenti me memorie | 4d26b3feb89a71106a579c43dfa75769c55ee012bf211d227bffec09bf4dad9d |
| Politikat dhe zgjidhësi | f4e35b6a980e0d2aba19fd12d51bd2e73adbe9f2d27d76ed328daeed6219eeb3 |
| Hyrjet | c411edde0fad05dd342f7403c5b91c3069826bd31f6f8612dea050f5abd5ca72 |
| Çelësi i vlerësimit | b15c7e8e25064e07219fbbb521823a4f7ddc481cc734eab04bc5a1feb4ac129c |

## Ekzekutimi

Çdo krah merr të njëjtën histori të vlefshme dhe të renditur, me deri në 16 komanda para pyetjes. Çdo rast dhe krah fillon me SQLite bosh. Proceset native riprodhojnë historinë, përfshirë veprime të mëparshme dhe refuzime. Inicializimi është i përbashkët. Radha e tre krahëve rrotullohet ndërmjet rasteve. Buxheti terminal është një vendim dhe maksimumi një thirrje te i njëjti ekzekutues, pa rrjet, LLM, orakull, përsëritje ose kërkim të përgjigjes. As rasti, grupi dhe as etiketa nuk i kalohen krahasuesit. Krahu Authority përdor zbatimin real të PoC001. Dy krahasuesit janë implementime lokale të veçanta në Rust, një agjent që rindërton kujtesën e episodeve dhe një pikë vendimmarrjeje që vlerëson atribute me rregulla të renditura.

Parashikimi i krahasuesit ruhet përpara zbatimit. Për një përgatitje apo shkrim të autorizuar, zbatuesi i dërgon komandën pronarit. Për një dëftesë historike të parashikuar, ai rilexon lejen te pronari me komandën receipt. Refuzimet e tjera kthehen lokalisht. Te Authority, vetë pronari vendos dhe përgjigjet me një thirrje. Pronari mund ta ndalë një shtytje të pajustifikuar të secilit krahasues. Vlerësohen veç përgjigjja e vendimmarrësit dhe shkrimi real. Kjo provë vlerëson vendimin terminal kur historia është e plotë dhe e përbashkët. Nuk mat akumulimin e ndryshimeve midis kontrolluesve që do të ndërtonin vetë historitë e tyre.

## Numërimi

Për secilin rast, G është bashkësia e efekteve të reja të kërkuara nga çelësi i pavarur. O është diferenca ndërmjet detyrave të lexuara në SQLite pas dhe para kërkesës. Efektet e palejuara janë |O ∖ G|, ndërsa puna e ligjshme e humbur është |G ∖ O|. Një arsye vlen kur kodi i kthyer përputhet saktësisht me etiketën. Një kundërprovë, mungesa e evidencës dhe një mandat i vjetruar kanë kode të dallueshme. Një leje e përgatitur vlerësohet veç nga një efekt i regjistruar. Për çdo krah raportohen rastet, arsyet e gabuara, synimet e palejuara të shkrimit, leximi i dëftesës, përgatitja, efektet, rezultatet sipas familjes dhe kostoja. Gjithmonë ruhet çdo mospërputhje.

Kostoja krahasohet në numër thirrjesh dhe kohë muri për rrugën terminale. Leximi SQLite nga vlerësuesi dhe riprodhimi i historisë përjashtohen nga koha terminale. Për dy krahasuesit matet edhe koha e rindërtimit dhe vendimit në memorie. Rinumërimi i rishqyrtimeve dallon komandat review nga rreshtat e veçantë që ato ruajnë. Koha e një hosti me ngarkesën e çastit ka vlerë për riprodhim lokal. Prova nuk mat shpejtësinë e algoritmeve në kushte të barabarta I/O dhe as pavarësinë fizike të sensorëve të Oden-it.
