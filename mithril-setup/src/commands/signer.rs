//! Command to setup a Mithril signer

use anyhow::anyhow;
use clap::Parser;
use tracing::info;

use crate::CommandContext;
use crate::runner::{RunOutcome, run};
use crate::setups::signer::{
    NETWORK, NETWORK_MAGIC, SIGNER_SETUP_RESULT, SignerEffectHandler, signer_schema,
};
use crate::tui::user_interface::TuiUserInterface;

/// Keys of the store values the signer values are guessed from: the Cardano network
///
/// See [network_from_store].
pub const SIGNER_GUESS_KEYS: [&str; 2] = [NETWORK, NETWORK_MAGIC];

/// Set up a Mithril signer
#[derive(Parser, Debug, Clone)]
pub struct SignerCommand {}

impl SignerCommand {
    /// Main command execution
    pub async fn execute(&self, context: CommandContext) -> anyhow::Result<()> {
        context.require_unstable("signer", None)?;
        info!("signer command");

        let user_interface = TuiUserInterface::new(signer_schema(), SIGNER_SETUP_RESULT)
            .with_guess_keys(&SIGNER_GUESS_KEYS);

        match run(&SignerEffectHandler::host(), &user_interface)
            .await
            .map_err(|reason| anyhow!(reason))?
        {
            RunOutcome::Completed => Ok(()),
            RunOutcome::Aborted => Err(anyhow!("Setup aborted by the user")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn signer_command_returns_error_when_unstable_is_not_enabled() {
        let context = CommandContext::new(false, false);
        let cmd = SignerCommand {};
        assert!(cmd.execute(context).await.is_err());
    }
}
