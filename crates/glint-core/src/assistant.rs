/// Reserved abstraction for the future redesigned Glint Assistant + `D:\PRJ\deepseek-voice`
/// local ASR/TTS pipeline. Intentionally kept clean and decoupled from legacy chat UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceState {
    Idle,
    Listening,
    Transcribing,
    Speaking,
}

#[derive(Debug, Clone)]
pub struct AssistantHistoryItem {
    pub id: u64,
    pub timestamp: String,
    pub summary: String,
}

pub trait VoiceProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn state(&self) -> VoiceState;
    fn start_listening(&mut self) -> Result<(), String>;
    fn stop_listening(&mut self) -> Result<Option<String>, String>;
}

/// Blank default provider until `D:\PRJ\deepseek-voice` integration is wired in.
#[derive(Debug, Default)]
pub struct UnconfiguredVoiceProvider;

impl VoiceProvider for UnconfiguredVoiceProvider {
    fn provider_name(&self) -> &'static str {
        "deepseek-voice (预留)"
    }

    fn state(&self) -> VoiceState {
        VoiceState::Idle
    }

    fn start_listening(&mut self) -> Result<(), String> {
        Err("语音模块尚未配置（预留接口）".to_string())
    }

    fn stop_listening(&mut self) -> Result<Option<String>, String> {
        Ok(None)
    }
}
