//! The user of a provider account (`OAuthUserResolver`, `OAuthUserFactory` and
//! `SocialIdentityLinker` of the PHP service).
//!
//! A provider account that is linked finds its user. Otherwise the e-mail address of the provider
//! must be verified; it then finds a confirmed local account, which the provider account is linked
//! to, or creates a confirmed account without a known password. An unconfirmed account is never
//! linked and never confirmed, and an account with a duplicate address is never touched.

use user_domain::social::{
    LinkGuard, SocialFlowError, SocialIdentity, SocialIdentityError, SocialProfile, SocialProvider,
};
use user_domain::user::{User, UserRecord, normalize_email};

use super::{SocialSignInError, SocialSignInPorts};

/// The bytes of the random password of a new account.
const PASSWORD_BYTES: usize = 32;

/// The longest initials of a new account.
const INITIALS_LENGTH: usize = 2;

/// The user of a sign-in.
#[derive(Debug)]
pub struct Resolved {
    /// The user.
    pub user: User,
    /// Whether the sign-in created the account.
    pub newly_created: bool,
}

/// Finds or creates the users of provider accounts.
#[derive(Debug, Clone, Copy)]
pub(super) struct Resolver<'a> {
    ports: &'a SocialSignInPorts,
}

impl<'a> Resolver<'a> {
    /// The resolver over `ports`.
    pub(super) const fn new(ports: &'a SocialSignInPorts) -> Self {
        Self { ports }
    }

    /// The user that `profile` of `provider` signs in as.
    pub(super) async fn resolve(
        &self,
        provider: SocialProvider,
        profile: &SocialProfile,
    ) -> Result<Resolved, SocialSignInError> {
        if let Some(user) = self.linked_user(provider, &profile.provider_id).await? {
            return Ok(Resolved {
                user,
                newly_created: false,
            });
        }
        if !profile.email_verified {
            return Err(SocialFlowError::UnverifiedProviderEmail.into());
        }
        if let Some(user) = self.user_with_email(&profile.email).await? {
            if !user.is_confirmed() {
                return Err(SocialSignInError::UnconfirmedAccountLink);
            }
            self.link(provider, profile, &user).await?;
            return Ok(Resolved {
                user,
                newly_created: false,
            });
        }
        let user = self.create_user(profile).await?;
        self.link(provider, profile, &user).await?;
        Ok(Resolved {
            user,
            newly_created: true,
        })
    }

    /// The owner of the linked provider account, whose last use is recorded.
    async fn linked_user(
        &self,
        provider: SocialProvider,
        provider_id: &str,
    ) -> Result<Option<User>, SocialSignInError> {
        let Some(identity) = self
            .ports
            .identities
            .find_by_account(provider, provider_id)
            .await?
        else {
            return Ok(None);
        };
        // The account is read before the link is written. A reset removes the link and changes the
        // password, so one that committed before the read leaves no link to write, and one that
        // commits after it leaves a password that opening the session refuses.
        let user = self
            .ports
            .users
            .find_by_id(&identity.user_id)
            .await?
            .ok_or(SocialSignInError::UserNotFound)?;
        let still_linked = self
            .ports
            .identities
            .touch_last_used(&identity.id, self.ports.clock.now())
            .await?;
        if still_linked {
            Ok(Some(user))
        } else {
            Err(SocialSignInError::AccountChanged)
        }
    }

    /// The only local account with `email`; several accounts that differ in case only refuse.
    async fn user_with_email(&self, email: &str) -> Result<Option<User>, SocialSignInError> {
        let mut owners = self
            .ports
            .users
            .find_by_email_case_insensitive(&normalize_email(email))
            .await?;
        match owners.len() {
            0 => Ok(None),
            1 => Ok(owners.pop()),
            _several => Err(SocialSignInError::DuplicateEmail),
        }
    }

    /// Links the provider account to `user`, unless the user unlinked it before.
    async fn link(
        &self,
        provider: SocialProvider,
        profile: &SocialProfile,
        user: &User,
    ) -> Result<(), SocialSignInError> {
        let user_id = user.id().to_string();
        if self
            .ports
            .unlinks
            .find(&user_id, provider, &profile.provider_id)
            .await?
            .is_some()
        {
            return Err(SocialSignInError::SocialIdentityUnlinked);
        }
        let identity = SocialIdentity::new(
            self.ports.ids.generate().to_string(),
            provider,
            profile.provider_id.clone(),
            user_id,
            self.ports.clock.now(),
        );
        // The account was read without a lock. A link to one that is gone, or that has another
        // address by now, would hand the account to the wrong owner of the address.
        let linked = self
            .ports
            .identities
            .link_if_unchanged(&identity, None, LinkGuard::Address(user.email()))
            .await
            .map_err(|error| match error {
                SocialIdentityError::Unlinked => SocialSignInError::SocialIdentityUnlinked,
                other @ (SocialIdentityError::ProviderAlreadyLinked
                | SocialIdentityError::ProviderAccountAlreadyLinked
                | SocialIdentityError::NotFound
                | SocialIdentityError::Unavailable) => SocialSignInError::Identity(other),
            })?;
        if linked {
            Ok(())
        } else {
            Err(SocialSignInError::LinkRefused)
        }
    }

    /// A confirmed account whose random password its owner does not know.
    async fn create_user(&self, profile: &SocialProfile) -> Result<User, SocialSignInError> {
        let password = self.ports.tokens.generate(PASSWORD_BYTES);
        let password_hash = self.ports.hasher.hash(&password).await?;
        let user = User::restore(UserRecord {
            id: self.ports.ids.generate(),
            email: profile.email.clone(),
            initials: initials(&profile.name, &profile.email),
            password_hash,
            confirmed: true,
            two_factor_enabled: false,
            two_factor_secret: None,
            last_accepted_totp_timestep: None,
            has_password: Some(false),
            pending_email: None,
            avatar_key: None,
        });
        self.ports.users.save(&user).await?;
        Ok(user)
    }
}

/// The first two characters of the name, else of the local part of the address.
pub(super) fn initials(name: &str, email: &str) -> String {
    let source = if name.trim().is_empty() {
        email.split_once('@').map_or(email, |(local, _)| local)
    } else {
        name.trim()
    };
    source.chars().take(INITIALS_LENGTH).collect()
}
