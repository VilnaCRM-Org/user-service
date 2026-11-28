<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Validator;

use App\Shared\Application\Provider\CurrentTimestampProviderInterface;
use App\Tests\Unit\UnitTestCase;
use App\User\Application\Validator\SudoModeValidator;
use App\User\Domain\Entity\AuthSession;
use App\User\Domain\Repository\AuthSessionRepositoryInterface;
use DateTimeImmutable;
use PHPUnit\Framework\MockObject\MockObject;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;

final class SudoModeValidatorTest extends UnitTestCase
{
    private const NOW = 1_800_000_000;

    private AuthSessionRepositoryInterface&MockObject $sessions;
    private SudoModeValidator $validator;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->sessions = $this->createMock(AuthSessionRepositoryInterface::class);
        $clock = $this->createMock(CurrentTimestampProviderInterface::class);
        $clock->method('currentTimestamp')->willReturn(self::NOW);

        $this->validator = new SudoModeValidator($this->sessions, $clock);
    }

    public function testAcceptsSessionCreatedWithinTheWindow(): void
    {
        $this->arrangeSession(self::NOW - 60);

        $this->validator->assertRecentAuthentication('session-id');

        $this->addToAssertionCount(1);
    }

    public function testAcceptsSessionAtTheExactEdgeOfTheWindow(): void
    {
        $this->arrangeSession(self::NOW - 300);

        $this->validator->assertRecentAuthentication('session-id');

        $this->addToAssertionCount(1);
    }

    public function testRejectsSessionOlderThanTheWindow(): void
    {
        $this->arrangeSession(self::NOW - 301);

        $this->expectReauthenticationRequired();

        $this->validator->assertRecentAuthentication('session-id');
    }

    public function testRejectsUnknownSession(): void
    {
        $this->sessions->method('findById')->with('session-id')->willReturn(null);

        $this->expectReauthenticationRequired();

        $this->validator->assertRecentAuthentication('session-id');
    }

    private function expectReauthenticationRequired(): void
    {
        $this->expectException(AccessDeniedHttpException::class);
        $this->expectExceptionMessage('Re-authentication required.');
    }

    private function arrangeSession(int $createdAtTimestamp): void
    {
        $createdAt = (new DateTimeImmutable())->setTimestamp($createdAtTimestamp);
        $this->sessions->method('findById')
            ->with('session-id')
            ->willReturn(new AuthSession(
                'session-id',
                $this->faker->uuid(),
                '127.0.0.1',
                'agent',
                $createdAt,
                $createdAt->modify('+1 day'),
                false,
            ));
    }
}
