<?php

declare(strict_types=1);

namespace App\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\UserConfirmedEvent;
use App\User\Domain\Factory\Event\UserConfirmedEventFactoryInterface;
use App\User\Domain\Factory\Event\UserUpdateEventFactoryInterface;
use App\User\Domain\ValueObject\UserUpdate;

interface UserInterface
{
    public function getId(): string;

    public function getEmail(): string;

    public function getInitials(): string;

    public function getPassword(): string;

    public function setPassword(string $password): void;

    public function upgradePasswordHash(string $newHash): void;

    public function enableTwoFactor(): void;

    public function disableTwoFactor(): void;

    public function getAvatarKey(): ?string;

    public function getAvatarUrl(): ?string;

    /**
     * Sets the profile photo (null key and URL remove it) and returns the previous key.
     */
    public function setAvatar(?string $key, ?string $url): ?string;

    public function setAvatarUrl(?string $url): void;

    public function confirm(
        ConfirmationToken $token,
        string $eventID,
        UserConfirmedEventFactoryInterface $userConfirmedEventFactory
    ): UserConfirmedEvent;

    public function hasPassword(): bool;

    public function isTwoFactorEnabled(): bool;

    public function isEmailChange(string $newEmail): bool;

    public function update(
        UserUpdate $updateData,
        ?string $hashedNewPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection;

    public function setInitialPassword(
        string $hashedPassword,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): DomainEventCollection;

    public function completeEmailChange(
        string $newEmail,
        string $eventID,
        UserUpdateEventFactoryInterface $userUpdateEventFactory,
    ): EmailChangedEvent;

    public function cancelEmailChange(): void;
}
