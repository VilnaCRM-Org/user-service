<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Event\Kafka;

use App\Shared\Application\Bus\Event\BusEnvelopeTooLargeException;
use App\Shared\Application\DTO\BusEnvelope;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\Tests\Unit\UnitTestCase;

final class BusEnvelopeEncoderTest extends UnitTestCase
{
    private const ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const OCCURRED_AT = '2026-11-28T10:15:30Z';

    public function testEncodesTheMembersInContractOrder(): void
    {
        $envelope = new BusEnvelope(
            self::ID,
            'user.account.all_sessions_revoked',
            self::OCCURRED_AT,
            ['code' => 'all_sessions_revoked', 'params' => ['revokedCount' => 2]],
            self::USER_ID
        );

        self::assertSame(
            implode('', [
                '{"id":"', self::ID, '","type":"user.account.all_sessions_revoked",',
                '"occurredAt":"2026-11-28T10:15:30Z","userId":"', self::USER_ID, '",',
                '"data":{"code":"all_sessions_revoked","params":{"revokedCount":2}}}',
            ]),
            BusEnvelopeEncoderFixture::encode($envelope)
        );
    }

    public function testOmitsTheUserIdWhenTheEventIsNotScoped(): void
    {
        self::assertSame(
            implode('', [
                '{"id":"', self::ID, '","type":"user.account.password_changed",',
                '"occurredAt":"2026-11-28T10:15:30Z","data":{"code":"password_changed"}}',
            ]),
            BusEnvelopeEncoderFixture::encode($this->envelope(['code' => 'password_changed']))
        );
    }

    public function testDoesNotEscapeSlashesOrUnicode(): void
    {
        $json = BusEnvelopeEncoderFixture::encode($this->envelope(['note' => 'a/b ї']));

        self::assertStringContainsString('"note":"a/b ї"', $json);
    }

    public function testAcceptsARecordOfExactlyTheMaximumSize(): void
    {
        $json = BusEnvelopeEncoderFixture::encode($this->envelopeOfSize(65536));

        self::assertSame(65536, strlen($json));
    }

    public function testRejectsARecordLargerThanTheMaximum(): void
    {
        $this->expectException(BusEnvelopeTooLargeException::class);
        $this->expectExceptionMessage(
            'Bus envelope record is 65537 bytes; the limit is 65536 bytes.'
        );

        BusEnvelopeEncoderFixture::encode($this->envelopeOfSize(65537));
    }

    private function envelopeOfSize(int $bytes): BusEnvelope
    {
        $empty = strlen(BusEnvelopeEncoderFixture::encode($this->envelope(['code' => ''])));

        return $this->envelope(['code' => str_repeat('a', $bytes - $empty)]);
    }

    /**
     * @param array<string, array<string, int|string>|string> $data
     */
    private function envelope(array $data): BusEnvelope
    {
        return new BusEnvelope(self::ID, 'user.account.password_changed', self::OCCURRED_AT, $data);
    }
}
