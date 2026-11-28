<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\DTO;

use App\Shared\Application\Bus\Event\BusEnvelopeTooLargeException;
use App\Shared\Application\DTO\BusEnvelope;
use App\Tests\Unit\UnitTestCase;
use InvalidArgumentException;

final class BusEnvelopeTest extends UnitTestCase
{
    private const ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const TYPE = 'user.password_changed';
    private const OCCURRED_AT = '2026-11-28T10:15:30Z';

    public function testExposesItsMembers(): void
    {
        $envelope = $this->envelope(['code' => 'password_changed'], self::USER_ID);

        self::assertSame(self::ID, $envelope->id());
        self::assertSame(self::TYPE, $envelope->type());
        self::assertSame(self::OCCURRED_AT, $envelope->occurredAt());
        self::assertSame(['code' => 'password_changed'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testSerializesTheMembersInContractOrder(): void
    {
        $envelope = new BusEnvelope(
            self::ID,
            'user.all_sessions_revoked',
            self::OCCURRED_AT,
            ['code' => 'all_sessions_revoked', 'params' => ['revokedCount' => 2]],
            self::USER_ID
        );

        self::assertSame(
            implode('', [
                '{"id":"', self::ID, '","type":"user.all_sessions_revoked",',
                '"occurredAt":"2026-11-28T10:15:30Z","userId":"', self::USER_ID, '",',
                '"data":{"code":"all_sessions_revoked","params":{"revokedCount":2}}}',
            ]),
            $envelope->toJson()
        );
    }

    public function testOmitsTheUserIdWhenTheEventIsNotScoped(): void
    {
        $envelope = $this->envelope(['code' => 'password_changed']);

        self::assertNull($envelope->userId());
        self::assertSame(
            implode('', [
                '{"id":"', self::ID, '","type":"user.password_changed",',
                '"occurredAt":"2026-11-28T10:15:30Z","data":{"code":"password_changed"}}',
            ]),
            $envelope->toJson()
        );
    }

    public function testDoesNotEscapeSlashesOrUnicode(): void
    {
        $json = $this->envelope(['note' => 'a/b ї'])->toJson();

        self::assertStringContainsString('"note":"a/b ї"', $json);
    }

    public function testTheRecordKeyIsTheOwnerWhenThereIsOne(): void
    {
        self::assertSame(self::USER_ID, $this->envelope([], self::USER_ID)->key());
        self::assertSame(self::ID, $this->envelope([])->key());
    }

    public function testRejectsAnIdThatIsNotALowercaseUuid(): void
    {
        $malformed = [
            '0195A5C2-7D52-7A11-9C3E-5B6D1F0A2E44',
            'user-0195a5c27d527a119c3e5b6d1f0a2e44',
            '0195a5c27d527a119c3e5b6d1f0a2e44',
            self::ID . "\n",
            'x' . self::ID,
            '',
        ];

        $this->assertAllRejected(
            'id',
            array_map(
                static fn (string $id): array => [$id, self::TYPE, self::OCCURRED_AT, null],
                $malformed
            )
        );
    }

    public function testRejectsATypeThatBreaksTheNamingRule(): void
    {
        $malformed = [
            'User.Password',
            '1user.x',
            'user..x',
            'user.',
            'user x',
            "user.x\n",
            '.user',
            '',
        ];

        $this->assertAllRejected(
            'type',
            array_map(
                static fn (string $type): array => [self::ID, $type, self::OCCURRED_AT, null],
                $malformed
            )
        );
    }

    public function testRejectsAnOccurredAtThatIsNotUtc(): void
    {
        $this->assertAllRejected(
            'occurredAt',
            array_map(
                static fn (string $time): array => [self::ID, self::TYPE, $time, null],
                $this->malformedTimes()
            )
        );
    }

    /**
     * @return list<string>
     */
    private function malformedTimes(): array
    {
        return [
            '2026-11-28T10:15:30+02:00',
            '2026-11-28T10:15:30',
            '2026-11-28',
            '2026-13-28T10:15:30Z',
            '2026-00-28T10:15:30Z',
            '2026-11-32T10:15:30Z',
            '2026-11-00T10:15:30Z',
            '2026-11-28T24:15:30Z',
            '2026-11-28T10:60:30Z',
            '2026-11-28T10:15:60Z',
            "2026-11-28T10:15:30Z\n",
            'x2026-11-28T10:15:30Z',
        ];
    }

    public function testRejectsAUserIdThatIsNotALowercaseUuid(): void
    {
        $this->assertAllRejected(
            'userId',
            array_map(
                static fn (string $id): array => [self::ID, self::TYPE, self::OCCURRED_AT, $id],
                ['USER-42', 'x' . self::USER_ID, self::USER_ID . "\n"]
            )
        );
    }

    public function testAcceptsATypeOfExactlyTheMaximumLength(): void
    {
        $type = str_repeat('a', 128);

        $envelope = new BusEnvelope(self::ID, $type, self::OCCURRED_AT, []);

        self::assertSame($type, $envelope->type());
    }

    public function testRejectsATypeLongerThanTheMaximum(): void
    {
        $this->expectException(InvalidArgumentException::class);
        $this->expectExceptionMessage('Bus envelope type is too long.');

        new BusEnvelope(self::ID, str_repeat('a', 129), self::OCCURRED_AT, []);
    }

    public function testAcceptsTheBoundariesOfTheCalendarTime(): void
    {
        $first = new BusEnvelope(self::ID, self::TYPE, '2026-01-01T00:00:00Z', []);
        $last = new BusEnvelope(self::ID, self::TYPE, '2026-12-31T23:59:59Z', []);

        self::assertSame('2026-01-01T00:00:00Z', $first->occurredAt());
        self::assertSame('2026-12-31T23:59:59Z', $last->occurredAt());
    }

    public function testAcceptsARecordOfExactlyTheMaximumSize(): void
    {
        $envelope = $this->envelopeOfSize(65536);

        self::assertSame(65536, strlen($envelope->toJson()));
    }

    public function testRejectsARecordLargerThanTheMaximum(): void
    {
        $this->expectException(BusEnvelopeTooLargeException::class);
        $this->expectExceptionMessage(
            'Bus envelope record is 65537 bytes; the limit is 65536 bytes.'
        );

        $this->envelopeOfSize(65537);
    }

    private function envelopeOfSize(int $bytes): BusEnvelope
    {
        $empty = strlen($this->envelope(['code' => ''])->toJson());

        return $this->envelope(['code' => str_repeat('a', $bytes - $empty)]);
    }

    /**
     * @param array<string, array<string, int|string>|string> $data
     */
    private function envelope(array $data, ?string $userId = null): BusEnvelope
    {
        return new BusEnvelope(self::ID, self::TYPE, self::OCCURRED_AT, $data, $userId);
    }

    /**
     * @param list<array{string, string, string, string|null}> $cases
     */
    private function assertAllRejected(string $member, array $cases): void
    {
        $rejected = array_filter(
            array_map(
                static function (array $case): ?string {
                    try {
                        new BusEnvelope($case[0], $case[1], $case[2], [], $case[3]);
                    } catch (InvalidArgumentException $exception) {
                        return $exception->getMessage();
                    }

                    return null;
                },
                $cases
            )
        );

        self::assertCount(count($cases), $rejected);
        self::assertSame(
            [sprintf('Bus envelope member "%s" is malformed.', $member)],
            array_values(array_unique($rejected))
        );
    }
}
