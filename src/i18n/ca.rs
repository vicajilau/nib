//! Catalan strings.

pub static STRINGS: &[(&str, &str)] = &[
    ("app_title", "Nib Display"),
    ("devices_group_title", "Dispositius connectats"),
    (
        "no_devices_title",
        "No hi ha cap dispositiu Android/iOS connectat",
    ),
    (
        "no_devices_subtitle",
        "Connecta el dispositiu amb un cable USB i obre l'app Nib",
    ),
    ("conn_usb", "USB"),
    ("conn_wifi", "Wi-Fi"),
    (
        "conn_wifi_tip",
        "Connectat per Wi-Fi amb una connexió xifrada i autenticada",
    ),
    ("pair_device", "Aparella"),
    ("forget_device", "Oblida"),
    ("forget_title", "Voleu oblidar {}?"),
    (
        "forget_body",
        "Deixaran de reconèixer-se i caldrà aparellar-los de nou per tornar-los a usar.",
    ),
    ("forget_cancel", "Cancel·la"),
    ("medium_recommended", "Recomanat"),
    (
        "medium_stop_to_change",
        "Atureu la transmissió per canviar de connexió",
    ),
    (
        "wifi_waiting_pair",
        "Esperant ser aparellat • Premeu Aparella",
    ),
    (
        "wifi_offline",
        "No és a la xarxa • Obriu l'app Nib al dispositiu. Si l'app s'ha reinstal·lat o el dispositiu ja no existeix, oblideu-lo i torneu-lo a aparellar",
    ),
    ("pair_code_title", "El dispositiu mostra aquest codi?"),
    (
        "pair_code_body",
        "Compareu-lo amb el codi de la pantalla del dispositiu. Aparelleu només si són idèntics.",
    ),
    ("pair_match", "Coincideixen"),
    ("pair_differ", "Són diferents"),
    ("pair_done", "Dispositiu aparellat"),
    ("pair_failed", "No s'ha completat l'aparellament"),
    (
        "conn_usb_tip",
        "Connectat per cable USB, sense depuració USB",
    ),
    ("gestures_group_title", "Tàctil i llapis"),
    ("row1_title", "Pantalla tàctil"),
    (
        "row1_subtitle",
        "Toca, arrossega i mantén premut com en qualsevol pantalla tàctil del GNOME",
    ),
    ("row2_title", "Llapis"),
    (
        "row2_subtitle",
        "Actua com a punter de precisió, sense pressió ni inclinació",
    ),
    ("start_stream", "Inicia la transmissió"),
    ("stop_stream", "Atura la transmissió"),
    ("device_disconnected", "Dispositiu desconnectat"),
    (
        "stream_cancelled",
        "Sol·licitud de transmissió cancel·lada per l'usuari",
    ),
    ("stream_error", "No s'ha pogut iniciar la transmissió"),
    (
        "stream_stopped_externally",
        "Transmissió aturada des del sistema",
    ),
    (
        "no_free_ports",
        "No queden ports lliures per a un altre dispositiu",
    ),
    ("tray_show", "Mostra la finestra principal"),
    ("tray_quit", "Surt"),
    ("tray_no_devices", "No hi ha cap dispositiu connectat"),
    ("tray_streaming_active", "Transmetent a"),
    ("tray_devices_connected", "Dispositius connectats:"),
    ("mode_title", "Mode de pantalla"),
    ("speaker_title", "So a la tauleta"),
    (
        "speaker_subtitle",
        "Afegeix la tauleta a les sortides de so. Tria-la a Configuració → So.",
    ),
    (
        "speaker_failed",
        "No s'ha pogut configurar la tauleta com a altaveu.",
    ),
        ("mic_title", "Tauleta com a micròfon"),
    ("mic_subtitle", "Afegeix la tauleta a les entrades de so, i només grava mentre això estigui activat. Tria-la a Configuració → So."),
    ("mic_failed", "No s'ha pogut configurar la tauleta com a micròfon."),
    ("mode_extend", "Estén"),
    ("mode_mirror", "Duplica"),
    ("wifi_reinstalled", "Pot ser que aquest dispositiu s'hagi reinstal·lat • Substituïu aquest aparellament i obriu Nib al dispositiu per aparellar-lo de nou"),
    ("replace_pairing", "Substitueix"),
    ("replace_next", "Obriu Nib al dispositiu i aparelleu-lo des d'aquesta llista"),
];
