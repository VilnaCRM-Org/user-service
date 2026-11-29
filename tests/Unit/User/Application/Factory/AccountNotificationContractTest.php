<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Shared\Domain\Bus\Event\DomainEvent;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\Tests\Unit\UnitTestCase;
use App\Tests\Unit\User\Application\Factory\Stub\AccountNotificationFactoryFixture;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\PasswordResetConfirmedEvent;
use App\User\Domain\Event\TwoFactorDisabledEvent;
use App\User\Domain\Event\TwoFactorEnabledEvent;
use App\User\Domain\Event\UserUpdatedEvent;

/**
 * Checks every account notification against the producer contract of
 * notification-service (docs/streaming-protocol.md, "The event object", and
 * its envelope parser): the record value is a JSON object whose `id` is a
 * lowercase hyphenated UUID, `type` an event type name of at most 128
 * characters, `occurredAt` an RFC 3339 UTC time and `data` any JSON value of
 * at most 64 KiB; `userId` is the optional scope member of
 * notification-service#16 and #22.
 */
final class AccountNotificationContractTest extends UnitTestCase
{
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const EVENT_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const EMAIL = 'owner@example.com';
    private const MAX_DATA_BYTES = 65536;
    private const UUID_PATTERN =
        '/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/';
    private const TYPE_PATTERN = '/^[a-z][a-z0-9]*([._-][a-z0-9]+)*$/';
    private const TIME_PATTERN = '/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/';

    private const FORBIDDEN_MEMBERS = [
        'email',
        'previousEmail',
        'newEmail',
        'oldEmail',
        'password',
        'token',
        'secret',
        'recoveryCode',
        'otp',
        'initials',
        'name',
    ];

    public function testEverySupportedChangeProducesAContractEnvelope(): void
    {
        $types = [];

        foreach ($this->supportedEvents() as $expectedType => $event) {
            $record = $this->recordOf($event);

            $this->assertEnvelopeMembers($record);
            self::assertSame($expectedType, $record['type']);
            self::assertSame(
                substr($expectedType, strlen('user.account.')),
                $record['data']['code']
            );
            $this->assertNoForbiddenMember($record);
            $types[] = $record['type'];
        }

        self::assertSame(array_unique($types), $types, 'every change has its own type');
    }

    public function testTheEnvelopeNeverContainsTheEmailAddressOfTheEvent(): void
    {
        foreach ($this->supportedEvents() as $event) {
            $envelope = AccountNotificationFactoryFixture::create()->create($event);
            self::assertNotNull($envelope);

            $json = BusEnvelopeEncoderFixture::encode($envelope);
            self::assertStringNotContainsString(self::EMAIL, $json);
        }
    }

    /**
     * @return array{
     *     id: string,
     *     type: string,
     *     occurredAt: string,
     *     userId: string,
     *     data: array<string, array<string, int|string>|string>
     * }
     */
    private function recordOf(DomainEvent $event): array
    {
        $envelope = AccountNotificationFactoryFixture::create()->create($event);
        self::assertNotNull($envelope);

        $json = BusEnvelopeEncoderFixture::encode($envelope);

        return json_decode($json, true, 512, JSON_THROW_ON_ERROR);
    }

    /**
     * @param array{
     *     id: string,
     *     type: string,
     *     occurredAt: string,
     *     userId: string,
     *     data: array<string, array<string, int|string>|string>
     * } $record
     */
    private function assertEnvelopeMembers(array $record): void
    {
        self::assertSame(['id', 'type', 'occurredAt', 'userId', 'data'], array_keys($record));
        self::assertMatchesRegularExpression(self::UUID_PATTERN, $record['id']);
        self::assertMatchesRegularExpression(self::TYPE_PATTERN, $record['type']);
        self::assertLessThanOrEqual(128, strlen($record['type']));
        self::assertMatchesRegularExpression(self::TIME_PATTERN, $record['occurredAt']);
        self::assertSame(self::USER_ID, $record['userId']);
        self::assertIsArray($record['data']);
        self::assertLessThanOrEqual(
            self::MAX_DATA_BYTES,
            strlen(json_encode($record['data'], JSON_THROW_ON_ERROR))
        );
    }

    /**
     * @return array<string, DomainEvent>
     */
    private function supportedEvents(): array
    {
        return [
            ...$this->accountEvents(),
            'user.account.two_factor_enabled' => new TwoFactorEnabledEvent(
                self::USER_ID,
                self::EMAIL,
                self::EVENT_ID
            ),
            'user.account.two_factor_disabled' => new TwoFactorDisabledEvent(
                self::USER_ID,
                self::EMAIL,
                self::EVENT_ID
            ),
            'user.account.all_sessions_revoked' => new AllSessionsRevokedEvent(
                self::USER_ID,
                'user_initiated',
                2,
                self::EVENT_ID
            ),
        ];
    }

    /**
     * @return array<string, DomainEvent>
     */
    private function accountEvents(): array
    {
        $previous = 'previous@example.com';
        $owner = [self::USER_ID, self::EMAIL];

        return [
            'user.account.password_changed' => new PasswordChangedEvent(
                ...$owner,
                ...[self::EVENT_ID]
            ),
            'user.account.password_reset' => new PasswordResetConfirmedEvent(
                self::USER_ID,
                self::EVENT_ID
            ),
            'user.account.email_changed' => new EmailChangedEvent(
                ...$owner,
                ...[$previous, self::EVENT_ID]
            ),
            'user.account.name_changed' => new UserUpdatedEvent(
                ...$owner,
                ...[$previous, true, self::EVENT_ID]
            ),
        ];
    }

    /**
     * @param array<array-key, scalar|array<array-key, scalar|array<array-key, scalar>>> $members
     */
    private function assertNoForbiddenMember(array $members): void
    {
        foreach ($members as $name => $value) {
            self::assertNotContains($name, self::FORBIDDEN_MEMBERS);

            if (is_array($value)) {
                $this->assertNoForbiddenMember($value);
            }
        }
    }
}
