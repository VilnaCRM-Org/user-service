<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\Shared\Domain\ValueObject\UuidInterface;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\UserConfirmedEvent;
use App\User\Domain\Exception\PasswordAlreadySetException;
use App\User\Domain\Factory\Event\UserConfirmedEventFactoryInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\ValueObject\UserUpdate;

class User implements UserInterface
{
    public const TWO_FACTOR_CODE_INVALID_MESSAGE = 'Invalid two-factor code.';
    public const TWO_FACTOR_SESSION_EXPIRED_MESSAGE = 'Invalid or expired two-factor session.';
    public const TWO_FACTOR_SETUP_NOT_INITIATED_MESSAGE = 'Two-factor setup not initiated.';
    public const TWO_FACTOR_NOT_ENABLED_MESSAGE = 'Two-factor authentication is not enabled.';
    public const TWO_FACTOR_ALREADY_ENABLED_MESSAGE =
        'Two-factor authentication is already enabled.';
    public const TWO_FACTOR_REAUTH_REQUIRED_MESSAGE = 'Re-authentication required.';

    private bool $confirmed;
    private bool $twoFactorEnabled;
    private ?string $twoFactorSecret;
    private string $normalizedEmail = '';
    private ?int $lastAcceptedTotpTimestep;
    // Null means unknown (a document stored before the field existed): never
    // written back as true, so the backfill can still tell the account apart.
    private ?bool $hasPassword = null;
    private ?string $pendingEmail = null;
    private ?string $avatarKey = null;
    private ?string $avatarUrl = null;

    public function __construct(
        private string $email,
        private string $initials,
        private string $password,
        private UuidInterface $id,
    ) {
        $this->normalizedEmail = self::normalizeEmail($email);
        $this->hasPassword = true;
        $this->confirmed = false;
        $this->twoFactorEnabled = false;
        $this->twoFactorSecret = null;
        $this->lastAcceptedTotpTimestep = null;
    }

    #[\Override]
    public function getId(): string
    {
        return (string) $this->id;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ORM hydration and test fixtures only.
     */
    public function setId(UuidInterface $id): void
    {
        $this->id = $id;
    }

    #[\Override]
    public function getEmail(): string
    {
        return $this->email;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ORM hydration and test fixtures only. Use update() for business logic.
     *
     * @see User::update()
     */
    public function setEmail(string $email): void
    {
        $this->email = $email;
        $this->normalizedEmail = self::normalizeEmail($email);
    }

    public function getNormalizedEmail(): string
    {
        return $this->normalizedEmail;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ORM hydration and test fixtures only. Kept in sync automatically when the email changes.
     */
    public function setNormalizedEmail(string $normalizedEmail): void
    {
        $this->normalizedEmail = $normalizedEmail;
    }

    #[\Override]
    public function getInitials(): string
    {
        return $this->initials;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ORM hydration and test fixtures only. Use update() for business logic.
     *
     * @see User::update()
     */
    public function setInitials(string $initials): void
    {
        $this->initials = $initials;
    }

    #[\Override]
    public function getPassword(): string
    {
        return $this->password;
    }

    /**
     * @internal For Doctrine ORM hydration only. Use update() for business logic.
     */
    #[\Override]
    public function setPassword(string $password): void
    {
        $this->password = $password;
        $this->hasPassword = true;
    }

    #[\Override]
    public function hasPassword(): bool
    {
        return $this->hasPassword ?? true;
    }

    /**
     * Whether the owner is known to have a password: false for social sign-in
     * only accounts and also for an account whose state is still unknown (a
     * document stored before the field existed and not yet backfilled). Guards
     * that must never lock an account out use this instead of hasPassword().
     */
    public function isPasswordKnown(): bool
    {
        return $this->hasPassword === true;
    }

    /**
     * Whether the account has a password set (false for social sign-in only accounts).
     */
    public function getHasPassword(): bool
    {
        return $this->hasPassword();
    }

    /**
     * Marks the stored password as one its owner does not know (social
     * sign-in accounts start with a random, never-disclosed password).
     */
    public function markPasswordAsUnknown(): void
    {
        $this->hasPassword = false;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration and test fixtures only.
     */
    public function setHasPassword(bool $hasPassword): void
    {
        $this->hasPassword = $hasPassword;
    }

    public function getPendingEmail(): ?string
    {
        return $this->pendingEmail;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration and test fixtures only.
     */
    public function setPendingEmail(?string $pendingEmail): void
    {
        $this->pendingEmail = $pendingEmail;
    }

    #[\Override]
    public function isEmailChange(string $newEmail): bool
    {
        // Compare with the live address, not the stored normalizedEmail: rows that
        // are not backfilled yet hold '' there and would read as a change.
        return self::normalizeEmail($newEmail) !== self::normalizeEmail($this->email);
    }

    #[\Override]
    public function upgradePasswordHash(string $newHash): void
    {
        $this->password = $newHash;
    }

    #[\Override]
    public function enableTwoFactor(): void
    {
        $this->twoFactorEnabled = true;
    }

    #[\Override]
    public function disableTwoFactor(): void
    {
        $this->twoFactorEnabled = false;
        $this->twoFactorSecret = null;
        $this->lastAcceptedTotpTimestep = null;
    }

    #[\Override]
    public function confirm(
        ConfirmationToken $token,
        string $eventID,
        UserConfirmedEventFactoryInterface $userConfirmedEventFactory
    ): UserConfirmedEvent {
        $this->confirmed = true;

        return $userConfirmedEventFactory->create($token, $eventID);
    }

    #[\Override]
    public function update(
        UserUpdate $updateData,
        ?string $hashedNewPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection {
        $events = $this->requestEmailChange(
            $updateData->newEmail,
            $eventID,
            $userUpdateEventFactory
        );

        $this->initials = $updateData->newInitials;

        if ($hashedNewPassword === null) {
            return $events;
        }

        $this->password = $hashedNewPassword;
        $this->hasPassword = true;

        return $events->add(
            $userUpdateEventFactory->createPasswordChanged(
                (string) $this->id,
                $this->email,
                $eventID
            )
        );
    }

    #[\Override]
    public function setInitialPassword(
        string $hashedPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection {
        if ($this->hasPassword()) {
            throw new PasswordAlreadySetException();
        }

        $this->password = $hashedPassword;
        $this->hasPassword = true;

        return new DomainEventCollection(
            $userUpdateEventFactory->createPasswordChanged(
                (string) $this->id,
                $this->email,
                $eventID
            )
        );
    }

    /**
     * Switches the account to the pending address. The caller proved control
     * of the new mailbox by presenting the confirmation token.
     */
    #[\Override]
    public function completeEmailChange(
        string $newEmail,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): EmailChangedEvent {
        $oldEmail = $this->email;
        $this->email = $newEmail;
        $this->normalizedEmail = self::normalizeEmail($newEmail);
        $this->confirmed = true;
        $this->pendingEmail = null;

        return $userUpdateEventFactory->createEmailChanged(
            $this,
            $oldEmail,
            $eventID
        );
    }

    #[\Override]
    public function cancelEmailChange(): void
    {
        $this->pendingEmail = null;
    }

    #[\Override]
    public function getAvatarKey(): ?string
    {
        return $this->avatarKey;
    }

    #[\Override]
    public function getAvatarUrl(): ?string
    {
        return $this->avatarUrl;
    }

    /**
     * Sets the profile photo (null key and URL remove it) and returns the previous key.
     */
    #[\Override]
    public function setAvatar(?string $key, ?string $url): ?string
    {
        $previousKey = $this->avatarKey;
        $this->avatarKey = $key;
        $this->avatarUrl = $url;

        return $previousKey;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration only. The URL is derived, never persisted.
     */
    #[\Override]
    public function setAvatarUrl(?string $url): void
    {
        $this->avatarUrl = $url;
    }

    public function isConfirmed(): bool
    {
        return $this->confirmed;
    }

    /**
     * @internal For Doctrine ORM hydration and test fixtures only.
     *
     * @psalm-api
     *
     * @see User::confirm()
     */
    public function setConfirmed(bool $confirmed): void
    {
        $this->confirmed = $confirmed;
    }

    #[\Override]
    public function isTwoFactorEnabled(): bool
    {
        return $this->twoFactorEnabled;
    }

    public function getTwoFactorSecret(): ?string
    {
        return $this->twoFactorSecret;
    }

    /**
     * Returns true when the supplied TOTP time-step has already been accepted
     * (or precedes the last accepted one), which means the code is a replay.
     */
    public function isTotpTimestepReplay(int $timestep): bool
    {
        return $this->lastAcceptedTotpTimestep !== null
            && $timestep <= $this->lastAcceptedTotpTimestep;
    }

    /**
     * Records a successfully accepted TOTP time-step so the same (or older)
     * code can never be replayed within its validity window. Callers MUST gate
     * this on {@see isTotpTimestepReplay()} — the validator rejects replayed or
     * older codes before recording — so only forward-moving time-steps ever
     * reach this setter.
     */
    public function recordAcceptedTotpTimestep(int $timestep): void
    {
        $this->lastAcceptedTotpTimestep = $timestep;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration and test fixtures only.
     */
    public function getLastAcceptedTotpTimestep(): ?int
    {
        return $this->lastAcceptedTotpTimestep;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration and test fixtures only.
     */
    public function setLastAcceptedTotpTimestep(?int $lastAcceptedTotpTimestep): void
    {
        $this->lastAcceptedTotpTimestep = $lastAcceptedTotpTimestep;
    }

    /**
     * @internal For Doctrine ORM hydration and test fixtures only.
     */
    public function setTwoFactorEnabled(bool $twoFactorEnabled): void
    {
        $this->twoFactorEnabled = $twoFactorEnabled;
    }

    /**
     * @internal For Doctrine ORM hydration and test fixtures only.
     */
    public function setTwoFactorSecret(?string $twoFactorSecret): void
    {
        $this->twoFactorSecret = $twoFactorSecret;
    }

    private function requestEmailChange(
        string $newEmail,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection {
        if (!$this->isEmailChange($newEmail)) {
            // Submitting the current address withdraws a change still awaiting
            // confirmation, so the pending request cannot be confirmed any more.
            $this->pendingEmail = null;

            return new DomainEventCollection();
        }

        $this->pendingEmail = $newEmail;

        return new DomainEventCollection(
            $userUpdateEventFactory->createEmailChangeRequested(
                $this,
                $newEmail,
                $eventID
            )
        );
    }

    /**
     * Pure, framework-free email normalization. Mirrors the application-layer
     * EmailNormalizer so persisted normalizedEmail values stay consistent with
     * the lookup keys used for case-insensitive uniqueness.
     */
    private static function normalizeEmail(string $email): string
    {
        return mb_strtolower(trim($email), 'UTF-8');
    }
}
