//! Italian strings.

pub static STRINGS: &[(&str, &str)] = &[
    ("app_title", "Nib Display"),
    ("devices_group_title", "Dispositivi connessi"),
    (
        "no_devices_title",
        "Nessun dispositivo Android/iOS connesso",
    ),
    (
        "no_devices_subtitle",
        "Collega il dispositivo con un cavo USB e apri l'app Nib",
    ),
    ("conn_usb", "USB"),
    ("conn_wifi", "Wi-Fi"),
    (
        "conn_wifi_tip",
        "Connesso via Wi-Fi con una connessione cifrata e autenticata",
    ),
    ("pair_device", "Associa"),
    ("forget_device", "Dimentica"),
    ("forget_title", "Dimenticare {}?"),
    (
        "forget_body",
        "Non si riconosceranno più e dovranno essere associati di nuovo per essere usati.",
    ),
    ("forget_cancel", "Annulla"),
    ("medium_recommended", "Consigliato"),
    (
        "medium_stop_to_change",
        "Interrompi la trasmissione per cambiare connessione",
    ),
    (
        "wifi_waiting_pair",
        "In attesa di associazione • Premi Associa",
    ),
    (
        "wifi_offline",
        "Non è in rete • Apri l'app Nib sul dispositivo, o dimenticalo se non esiste più",
    ),
    ("pair_code_title", "Il dispositivo mostra questo codice?"),
    (
        "pair_code_body",
        "Confrontalo con il codice sullo schermo del dispositivo. Associa solo se sono identici.",
    ),
    ("pair_match", "Coincidono"),
    ("pair_differ", "Sono diversi"),
    ("pair_done", "Dispositivo associato"),
    ("pair_failed", "Associazione non completata"),
    ("conn_usb_tip", "Connesso tramite cavo USB, senza debug USB"),
    ("gestures_group_title", "Touch e pennino"),
    ("row1_title", "Touchscreen"),
    (
        "row1_subtitle",
        "Tocca, trascina e tieni premuto come su qualsiasi touchscreen GNOME",
    ),
    ("row2_title", "Pennino"),
    (
        "row2_subtitle",
        "Funziona come puntatore di precisione, senza pressione né inclinazione",
    ),
    ("start_stream", "Avvia trasmissione"),
    ("stop_stream", "Interrompi trasmissione"),
    ("device_disconnected", "Dispositivo disconnesso"),
    (
        "stream_cancelled",
        "Richiesta di trasmissione annullata dall'utente",
    ),
    ("stream_error", "Impossibile avviare la trasmissione"),
    (
        "stream_stopped_externally",
        "Trasmissione interrotta dal sistema",
    ),
    (
        "no_free_ports",
        "Nessuna porta libera per un altro dispositivo",
    ),
    ("tray_show", "Mostra finestra principale"),
    ("tray_quit", "Esci"),
    ("tray_no_devices", "Nessun dispositivo connesso"),
    ("tray_streaming_active", "Trasmissione attiva verso"),
    ("tray_devices_connected", "Dispositivi connessi:"),
    ("mode_title", "Modalità schermo"),
    ("speaker_title", "Audio sul tablet"),
    (
        "speaker_subtitle",
        "Aggiunge il tablet alle uscite audio. Sceglilo in Impostazioni → Suono.",
    ),
    (
        "speaker_failed",
        "Impossibile configurare il tablet come altoparlante.",
    ),
        ("mic_title", "Tablet come microfono"),
    ("mic_subtitle", "Aggiunge il tablet agli ingressi audio e registra solo finché questa opzione è attiva. Sceglilo in Impostazioni → Suono."),
    ("mic_failed", "Impossibile configurare il tablet come microfono."),
    ("mode_extend", "Estendi"),
    ("mode_mirror", "Duplica"),
];
