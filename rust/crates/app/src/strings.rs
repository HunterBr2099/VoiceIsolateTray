use voiceisolate_core::Settings;
use windows::Win32::Globalization::GetUserDefaultUILanguage;

pub struct Strings {
    portuguese: bool,
}

impl Strings {
    pub fn from_settings(settings: &Settings) -> Self {
        let portuguese = match settings.language.as_str() {
            "pt" => true,
            "en" => false,
            _ => {
                // Primary language ID 0x16 = LANG_PORTUGUESE
                let lang_id = unsafe { GetUserDefaultUILanguage() };
                (lang_id & 0x03FF) == 0x16
            }
        };
        Self { portuguese }
    }

    pub fn get(&self, key: &'static str) -> &'static str {
        let idx = if self.portuguese { 0 } else { 1 };
        let pair: [&'static str; 2] = match key {
            "tagline" => ["Sua voz. Menos ruído.", "Your voice. Less noise."],
            "studio" => ["ESTÚDIO DE VOZ  /  TEMPO REAL", "VOICE STUDIO  /  REAL TIME"],
            "filters" => ["FILTROS E MONITORAÇÃO", "FILTERS AND MONITORING"],
            "meter" => ["Nível de entrada do microfone", "Microphone input level"],
            "routeDestination" => ["Entrada no Discord/OBS", "Input in Discord/OBS"],
            "routeWarning" => [
                "Ao compartilhar a tela, exclua o áudio do cabo.",
                "Exclude cable audio when sharing your screen.",
            ],
            "routeOtherEnd" => ["ponta de gravação do cabo", "cable recording endpoint"],
            "deviceMissing" => ["Dispositivo não selecionado", "Device not selected"],
            "strongSuppression" => ["Ruído fortemente reduzido", "Noise strongly reduced"],
            "reconnectWaiting" => [
                "Reconectando o microfone selecionado...",
                "Reconnecting selected microphone...",
            ],
            "reconnectCancel" => ["Cancelar reconexão", "Cancel reconnect"],
            "reconnectDetail" => [
                "Aguardando o mesmo microfone por até 2 minutos.",
                "Waiting up to 2 minutes for the same microphone.",
            ],
            "reconnected" => [
                "Captura retomada no mesmo microfone.",
                "Capture resumed on the same microphone.",
            ],
            "input" => ["MICROFONE REAL", "PHYSICAL MICROPHONE"],
            "output" => ["SAÍDA PARA O CABO VIRTUAL", "VIRTUAL CABLE PLAYBACK OUTPUT"],
            "route" => [
                "Na chamada, selecione a outra ponta do cabo como microfone.",
                "In your call, select the other cable endpoint as microphone.",
            ],
            "start" => ["Iniciar microfone", "Start microphone"],
            "stop" => ["Parar microfone", "Stop microphone"],
            "suppression" => ["Supressão de ruído", "Noise suppression"],
            "strength" => ["Intensidade", "Strength"],
            "focus" => ["Foco em fala (VAD)", "Speech focus (VAD)"],
            "focusTip" => [
                "Atenua trechos sem fala. RNNoise não separa sua voz de outras pessoas.",
                "Attenuates non-speech. RNNoise cannot separate your voice from other speakers.",
            ],
            "share" => [
                "Compartilhar tela: bloquear monitoração",
                "Screen sharing: block monitoring",
            ],
            "shareTip" => [
                "Evita uma rota de retorno. A chamada ainda deve capturar só uma vez cada fonte de áudio.",
                "Prevents a monitor return path. Your call must still capture each audio source only once.",
            ],
            "monitor" => ["Ouvir microfone limpo", "Listen to clean microphone"],
            "monitorDevice" => ["FONES PARA MONITORAÇÃO", "MONITOR HEADPHONES"],
            "monitorConfirm" => [
                "Use FONES, nunca alto-falantes. A monitoração começa em volume baixo, mas não há cancelamento de eco. Está usando fones?",
                "Use HEADPHONES, never speakers. Monitoring starts quietly, but there is no echo cancellation. Are you wearing headphones?",
            ],
            "advanced" => ["Configurações avançadas", "Advanced settings"],
            "refresh" => ["Atualizar dispositivos", "Refresh devices"],
            "sharingHelp" => [
                "Ajuda: voz duplicada ao compartilhar",
                "Help: doubled voice while sharing",
            ],
            "sharingHelpBody" => [
                "A captura de áudio da tela pode incluir a reprodução do cabo virtual mesmo sem monitoração.\n\nVB-CABLE: no painel de controle do driver, verifique Options > Enable Loopback Streaming. O manual descreve esta opção como captura da ponta de reprodução; desativá-la é uma medida a testar.\n\nDiscord/Meet: prefira compartilhar o áudio da aba ou aplicativo desejado. Não inclua o microfone virtual novamente no áudio compartilhado.\n\nParsec: o modo New de Echo Cancelling pode capturar todas as saídas, inclusive virtuais. Verifique a exclusão de processos e o dispositivo de áudio do host.",
                "Screen audio capture can include the virtual cable playback even with monitoring disabled.\n\nVB-CABLE: in the driver control panel, check Options > Enable Loopback Streaming. Its manual describes this as playback endpoint capture; disabling it is a mitigation to test.\n\nDiscord/Meet: prefer sharing audio from the intended tab or application. Do not include the virtual microphone a second time in shared audio.\n\nParsec: New Echo Cancelling may capture all outputs, including virtual ones. Check process exclusions and the host audio device.",
            ],
            "autostart" => ["Abrir com o Windows", "Start with Windows"],
            "resume" => [
                "Capturar ao abrir ou conectar",
                "Capture on launch or reconnect",
            ],
            "theme" => ["Tema", "Theme"],
            "language" => ["Idioma", "Language"],
            "automatic" => ["Automático", "Automatic"],
            "light" => ["Claro", "Light"],
            "dark" => ["Escuro", "Dark"],
            "buffer" => [
                "Buffer WASAPI (reinicie o áudio)",
                "WASAPI buffer (restart audio)",
            ],
            "hotkey" => ["Atalho de supressão", "Suppression shortcut"],
            "hotkeyHint" => [
                "Atalho global atual (ex.: Ctrl+Alt+N).",
                "Current global shortcut (e.g., Ctrl+Alt+N).",
            ],
            "hotkeyError" => [
                "Atalho inválido ou em uso. O atalho anterior foi mantido.",
                "Invalid shortcut or already in use. Previous shortcut kept.",
            ],
            "hotkeyUnavailable" => [
                "Não foi possível registrar o atalho salvo. Escolha outro em Avançadas.",
                "Saved shortcut could not be registered. Choose another in Advanced.",
            ],
            "ready" => ["Pronto · microfone parado", "Ready · microphone stopped"],
            "active" => ["Ao vivo · supressão ligada", "Live · suppression on"],
            "bypass" => ["Ao vivo · supressão desligada", "Live · suppression off"],
            "muted" => ["Microfone silenciado", "Microphone muted"],
            "mute" => ["Silenciar microfone", "Mute microphone"],
            "unmute" => ["Reativar microfone", "Unmute microphone"],
            "error" => ["Áudio interrompido", "Audio interrupted"],
            "missing" => [
                "Selecione o microfone e a saída virtual. Se não houver cabo, instale um driver virtual separadamente.",
                "Select the microphone and virtual output. If no cable is available, install a virtual driver separately.",
            ],
            "unknownRoute" => [
                "Esta saída não foi reconhecida como cabo virtual. Confirme que é a ponta de reprodução de um driver virtual, e NÃO seus alto-falantes. Continuar?",
                "This output was not recognized as a virtual cable. Confirm it is a virtual driver's playback endpoint, NOT your speakers. Continue?",
            ],
            "defaultCable" => [
                "O cabo é uma saída padrão do Windows. Isso pode misturar som do PC e duplicar sua voz ao compartilhar. Configure os alto-falantes/fones como saída padrão antes de continuar.",
                "The cable is a Windows default output. This can mix PC sound and duplicate your voice while sharing. Set speakers/headphones as default output before continuing.",
            ],
            "open" => ["Abrir painel", "Open panel"],
            "exit" => ["Sair", "Exit"],
            "off" => ["Desligado", "Off"],
            "low" => ["Baixa", "Low"],
            "medium" => ["Média", "Medium"],
            "high" => ["Alta", "High"],
            "ultra" => ["Ultra", "Ultra"],
            "local" => [
                "100% local · RNNoise · 48 kHz · Rust",
                "100% local · RNNoise · 48 kHz · Rust",
            ],
            "latency" => ["Latência estimada", "Estimated latency"],
            "diagnostics" => ["Salvar diagnóstico (sem áudio)", "Save diagnostics (no audio)"],
            "saved" => ["Diagnóstico salvo em", "Diagnostics saved to"],
            "licenses" => ["Licenças", "Licenses"],
            "settingsError" => [
                "Não foi possível salvar as configurações. Veja app.log.",
                "Could not save settings. See app.log.",
            ],
            "privacy" => [
                "Parar encerra a captura. Desligar supressão mantém o microfone ativo.",
                "Stop ends capture. Switching suppression off keeps the microphone live.",
            ],
            "restart" => [
                "Dispositivo perdido ou computador suspenso. Inicie novamente para reconectar.",
                "Device lost or computer suspended. Start again to reconnect.",
            ],
            "noSpeakerIsolation" => [
                "Separação de locutores: indisponível neste modelo.",
                "Speaker separation: unavailable in this model.",
            ],
            _ => return key,
        };
        pair[idx]
    }
}
