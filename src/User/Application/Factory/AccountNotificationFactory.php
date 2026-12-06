<?php

declare(strict_types=1);

namespace App\User\Application\Factory;

use App\Shared\Application\DTO\BusEnvelope;
use App\Shared\Domain\Bus\Event\DomainEvent;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\PasswordResetConfirmedEvent;
use App\User\Domain\Event\TwoFactorDisabledEvent;
use App\User\Domain\Event\TwoFactorEnabledEvent;
use App\User\Domain\Event\UserUpdatedEvent;
use DateTimeImmutable;
use DateTimeZone;
use Symfony\Component\Uid\Factory\NameBasedUuidFactory;

/**
 * Turns an account domain event into the notification envelope that
 * notification-service delivers to the account owner.
 *
 * The envelope `data` holds a stable type code and its parameters only.
 * E-mail addresses, names, tokens and codes of the domain event are never
 * read, so they cannot leak into the bus.
 */
final readonly class AccountNotificationFactory
{
    private const TYPE_PREFIX = 'user.account.';
    private const PASSWORD_CHANGE_REASON = 'password_change';

    /**
     * @param NameBasedUuidFactory $envelopeIdFactory builds the envelope id from a
     *                                                name; its namespace is configured in
     *                                                services.yaml and must never change
     */
    public function __construct(private NameBasedUuidFactory $envelopeIdFactory)
    {
    }

    /**
     * Returns null when the event is not an account notification, or when it
     * carries no change the owner must hear about.
     */
    public function create(DomainEvent $event): ?BusEnvelope
    {
        $description = $this->describe($event);
        if ($description === null) {
            return null;
        }

        [$userId, $code] = $description;
        $type = self::TYPE_PREFIX . $code;

        return new BusEnvelope(
            $this->envelopeId($event, $type),
            $type,
            $this->occurredAt($event),
            $this->data($code, $description[2] ?? []),
            $userId
        );
    }

    /**
     * @return array{0: string, 1: string, 2?: array<string, int|string>}|null
     */
    private function describe(DomainEvent $event): ?array
    {
        return match (true) {
            $event instanceof PasswordChangedEvent => $this->passwordChange($event),
            $event instanceof PasswordResetConfirmedEvent => [$event->userId, 'password_reset'],
            $event instanceof EmailChangedEvent => [$event->userId, 'email_changed'],
            $event instanceof UserUpdatedEvent => $this->nameChange($event),
            $event instanceof TwoFactorEnabledEvent => [$event->userId, 'two_factor_enabled'],
            $event instanceof TwoFactorDisabledEvent => [$event->userId, 'two_factor_disabled'],
            $event instanceof AllSessionsRevokedEvent => $this->sessionsRevoked($event),
            default => null,
        };
    }

    /**
     * An event serialized before userId existed has no owner to address.
     *
     * @return array{0: string, 1: string}|null
     */
    private function passwordChange(PasswordChangedEvent $event): ?array
    {
        return $event->userId === null ? null : [$event->userId, 'password_changed'];
    }

    /**
     * Nothing to tell when no session was revoked, or when the revocation
     * is the side effect of a password change: user.account.password_changed
     * already covers it.
     *
     * @return array{0: string, 1: string, 2: array<string, int|string>}|null
     */
    private function sessionsRevoked(AllSessionsRevokedEvent $event): ?array
    {
        if ($event->revokedCount === 0 || $event->reason === self::PASSWORD_CHANGE_REASON) {
            return null;
        }

        return [
            $event->userId,
            'all_sessions_revoked',
            ['reason' => $event->reason, 'revokedCount' => $event->revokedCount],
        ];
    }

    /**
     * @return array{0: string, 1: string}|null
     */
    private function nameChange(UserUpdatedEvent $event): ?array
    {
        return $event->fullNameChanged ? [$event->userId, 'name_changed'] : null;
    }

    /**
     * Several domain events of one command share one event id, so the type
     * is part of the name: the same domain event always gets the same
     * envelope id. notification-service does not deduplicate: clients do, by that id.
     */
    private function envelopeId(DomainEvent $event, string $type): string
    {
        return $this->envelopeIdFactory
            ->create($event->eventId() . '|' . $type)
            ->toRfc4122();
    }

    private function occurredAt(DomainEvent $event): string
    {
        return (new DateTimeImmutable($event->occurredOn()))
            ->setTimezone(new DateTimeZone('UTC'))
            ->format('Y-m-d\TH:i:s\Z');
    }

    /**
     * @param array<string, int|string> $params
     *
     * @return array<string, array<string, int|string>|string>
     */
    private function data(string $code, array $params): array
    {
        if ($params === []) {
            return ['code' => $code];
        }

        return ['code' => $code, 'params' => $params];
    }
}
