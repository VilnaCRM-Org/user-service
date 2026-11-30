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
 * Runs the conformance kit of notification-service (docs/event-types.json and
 * docs/conformance/invalid-envelopes.json of PR #35) against the serializer.
 */
final class AccountNotificationRegistryConformanceTest extends UnitTestCase
{
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e00';
    private const EVENT_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const EMAIL = 'owner@example.com';
    private const NOT_AN_ENVELOPE = 'not a JSON object with the envelope members';
    private const UUID = '/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/D';
    private const MEMBER_PATTERNS = [
        'id' => self::UUID,
        'type' => '/^[a-z][a-z0-9]*([._-][a-z0-9]+)*$/D',
        'occurredAt' => '/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/D',
        'userId' => self::UUID,
        'projectId' => self::UUID,
    ];

    public function testEveryRegisteredTypeIsWrittenWithTheRegisteredData(): void
    {
        $types = $this->registeredTypes();
        self::assertCount(7, $types);

        foreach ($types as $type) {
            self::assertSame('user-service', $type['owner']);
            self::assertSame('user', $type['scope']);

            foreach ($type['samples'] as $sample) {
                $record = $this->recordOf($this->eventFor($type['name'], $sample));

                self::assertSame($type['name'], $record['type']);
                self::assertSame($sample, $record['data']);
                self::assertSame(self::USER_ID, $record['userId']);
                self::assertArrayNotHasKey('projectId', $record);
            }
        }
    }

    public function testNoWrittenRecordIsOneTheServiceSkips(): void
    {
        foreach ($this->registeredTypes() as $type) {
            $event = $this->eventFor($type['name'], $type['samples'][0]);
            $envelope = AccountNotificationFactoryFixture::create()->create($event);
            self::assertNotNull($envelope);

            self::assertNull(
                $this->skipReason(BusEnvelopeEncoderFixture::encode($envelope)),
                $type['name']
            );
        }
    }

    public function testTheContractCheckRejectsEveryInvalidCase(): void
    {
        foreach ($this->invalidCases() as $case) {
            self::assertSame($case['reason'], $this->skipReason($case['record']), $case['name']);
        }
    }

    /**
     * The reason notification-service skips the record, or null when it reads it.
     */
    private function skipReason(string $json): ?string
    {
        $record = json_decode($json, true);

        if (!is_array($record) || !$this->isEnvelopeObject($json, $record)) {
            return self::NOT_AN_ENVELOPE;
        }

        foreach (self::MEMBER_PATTERNS as $member => $pattern) {
            if (array_key_exists($member, $record) && !$this->isMatch($pattern, $record[$member])) {
                return 'invalid ' . $member;
            }
        }

        return null;
    }

    /**
     * @param array<array-key, string|int|array<string, string|int>|null> $record
     */
    private function isEnvelopeObject(string $json, array $record): bool
    {
        $members = preg_match_all('/"(id|type|occurredAt|data|userId|projectId)":/', $json);

        return !array_is_list($record)
            && $members === count($record)
            && array_key_exists('data', $record)
            && array_key_exists('id', $record)
            && array_key_exists('type', $record)
            && array_key_exists('occurredAt', $record);
    }

    /**
     * @param array<string, int|string>|int|string|null $value
     */
    private function isMatch(string $pattern, array|int|string|null $value): bool
    {
        return is_string($value) && preg_match($pattern, $value) === 1;
    }

    /**
     * @return list<array{
     *     name: string,
     *     owner: string,
     *     scope: string,
     *     samples: list<array<string, string|int|array<string, string|int>>>
     * }>
     */
    private function registeredTypes(): array
    {
        return $this->stub('event-types.json')['types'];
    }

    /**
     * @return list<array{name: string, reason: string, record: string}>
     */
    private function invalidCases(): array
    {
        return $this->stub('invalid-envelopes.json')['cases'];
    }

    /**
     * @return array<string, list<array<string, string|int|array<string, string|int>>>>
     */
    private function stub(string $file): array
    {
        $json = file_get_contents(__DIR__ . '/Stub/' . $file);
        self::assertIsString($json);

        return json_decode($json, true, 512, JSON_THROW_ON_ERROR);
    }

    /**
     * @return array<string, string|array<string, string|int>>
     */
    private function recordOf(DomainEvent $event): array
    {
        $envelope = AccountNotificationFactoryFixture::create()->create($event);
        self::assertNotNull($envelope);

        return json_decode(
            BusEnvelopeEncoderFixture::encode($envelope),
            true,
            512,
            JSON_THROW_ON_ERROR
        );
    }

    /**
     * @param array<string, string|int|array<string, string|int>> $sample
     */
    private function eventFor(string $type, array $sample): DomainEvent
    {
        if ($type === 'user.account.all_sessions_revoked') {
            return new AllSessionsRevokedEvent(
                self::USER_ID,
                $sample['params']['reason'],
                $sample['params']['revokedCount'],
                self::EVENT_ID
            );
        }

        return $this->ownerEventFor($type);
    }

    private function ownerEventFor(string $type): DomainEvent
    {
        $owner = [self::USER_ID, self::EMAIL];

        return match ($type) {
            'user.account.password_changed' => new PasswordChangedEvent(
                ...$owner,
                ...[self::EVENT_ID]
            ),
            'user.account.password_reset' => new PasswordResetConfirmedEvent(
                self::USER_ID,
                self::EVENT_ID
            ),
            default => $this->securityEventFor($type),
        };
    }

    private function securityEventFor(string $type): DomainEvent
    {
        $owner = [self::USER_ID, self::EMAIL];

        return match ($type) {
            'user.account.email_changed' => new EmailChangedEvent(
                ...$owner,
                ...['previous@example.com', self::EVENT_ID]
            ),
            'user.account.name_changed' => new UserUpdatedEvent(
                ...$owner,
                ...['previous@example.com', true, self::EVENT_ID]
            ),
            'user.account.two_factor_enabled' => new TwoFactorEnabledEvent(
                ...$owner,
                ...[self::EVENT_ID]
            ),
            'user.account.two_factor_disabled' => new TwoFactorDisabledEvent(
                ...$owner,
                ...[self::EVENT_ID]
            ),
        };
    }
}
