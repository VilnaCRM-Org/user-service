<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\Shared\Domain\ValueObject\UuidInterface;
use App\User\Domain\Event\UserConfirmedEvent;
use App\User\Domain\Factory\Event\UserConfirmedEventFactoryInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\ValueObject\UserUpdate;

class User implements UserInterface
{
    private bool $confirmed;
    private bool $twoFactorEnabled;
    private ?string $twoFactorSecret;
    private string $normalizedEmail = '';
    private ?int $lastAcceptedTotpTimestep;
    private ?string $avatarKey = null;
    private ?string $avatarUrl = null;

    public function __construct(
        private string $email,
        private string $initials,
        private string $password,
        private UuidInterface $id,
    ) {
        $this->normalizedEmail = self::normalizeEmail($email);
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
        string $hashedNewPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection {
        $events = new DomainEventCollection();

        $events = $events->merge($this->processNewEmail(
            $updateData->newEmail,
            $eventID,
            $userUpdateEventFactory
        ));
        $events = $events->merge($this->processNewPassword(
            $updateData->newPassword,
            $updateData->oldPassword,
            $eventID,
            $userUpdateEventFactory
        ));

        $this->initials = $updateData->newInitials;
        $this->password = $hashedNewPassword;

        return $events;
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
     * Replaces the profile photo and returns the key of the replaced one.
     */
    #[\Override]
    public function changeAvatar(string $key, string $url): ?string
    {
        $previousKey = $this->avatarKey;
        $this->avatarKey = $key;
        $this->avatarUrl = $url;

        return $previousKey;
    }

    /**
     * Removes the profile photo and returns the key of the removed one.
     */
    #[\Override]
    public function removeAvatar(): ?string
    {
        $previousKey = $this->avatarKey;
        $this->avatarKey = null;
        $this->avatarUrl = null;

        return $previousKey;
    }

    /**
     * @psalm-api
     *
     * @internal For Doctrine ODM hydration only. The URL is derived, never persisted.
     */
    #[\Override]
    public function exposeAvatarUrl(?string $url): void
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

    private function processNewEmail(
        string $newEmail,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection {
        if (
            self::normalizeEmail($newEmail) === self::normalizeEmail($this->email)
        ) {
            return new DomainEventCollection();
        }

        $oldEmail = $this->email;
        $this->email = $newEmail;
        $this->normalizedEmail = self::normalizeEmail($newEmail);
        $this->confirmed = false;

        return new DomainEventCollection(
            $userUpdateEventFactory->createEmailChanged(
                $this,
                $oldEmail,
                $eventID
            )
        );
    }

    private function processNewPassword(
        string $newPassword,
        string $oldPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory
    ): DomainEventCollection {
        if ($newPassword === $oldPassword) {
            return new DomainEventCollection();
        }

        return new DomainEventCollection(
            $userUpdateEventFactory->createPasswordChanged(
                $this->email,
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
