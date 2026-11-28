<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\CommandHandler;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Factory\IssuedSessionFactoryInterface;
use App\User\Application\Factory\PasskeyAuthenticationResultFactory;
use App\User\Application\Service\PasskeyAuthenticationIssuer;
use App\User\Infrastructure\Publisher\SignInPublisherInterface;
use PHPUnit\Framework\MockObject\MockObject;
use Psr\Log\LoggerInterface;
use RuntimeException;

final class PasskeyAuthenticationIssuerFailureTest extends UnitTestCase
{
    private SignInPublisherInterface&MockObject $signInPublisher;
    private LoggerInterface&MockObject $logger;
    private PasskeyAuthenticationIssuer $issuer;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->signInPublisher = $this->createMock(SignInPublisherInterface::class);
        $this->logger = $this->createMock(LoggerInterface::class);
        $this->issuer = new PasskeyAuthenticationIssuer(
            new PasskeyAuthenticationResultFactory(
                $this->createMock(IssuedSessionFactoryInterface::class)
            ),
            $this->signInPublisher,
            $this->logger
        );
    }

    public function testPublishFailureForwardsTheFailureDetails(): void
    {
        $email = $this->faker->safeEmail();
        $ipAddress = $this->faker->ipv4();
        $userAgent = $this->faker->userAgent();
        $this->signInPublisher->expects($this->once())
            ->method('publishFailed')
            ->with($email, $ipAddress, $userAgent, 'invalid_passkey');
        $this->logger->expects($this->never())->method('warning');

        $this->issuer->publishFailure($email, $ipAddress, $userAgent, 'invalid_passkey');
    }

    public function testPublishFailureLogsDispatchErrorsWithFullContext(): void
    {
        $ipAddress = $this->faker->ipv4();
        $userAgent = $this->faker->userAgent();
        $thrown = new RuntimeException('Event bus unavailable.');
        $this->signInPublisher->expects($this->once())
            ->method('publishFailed')
            ->willThrowException($thrown);
        $this->expectDispatchWarning($thrown, $ipAddress, $userAgent);

        $this->issuer->publishFailure(
            $this->faker->safeEmail(),
            $ipAddress,
            $userAgent,
            'invalid_passkey'
        );
    }

    private function expectDispatchWarning(
        RuntimeException $thrown,
        string $ipAddress,
        string $userAgent
    ): void {
        $this->logger->expects($this->once())
            ->method('warning')
            ->with(
                'Passkey sign-in failure event dispatch failed.',
                self::callback(
                    static fn (array $context): bool => $context === [
                        'exception' => $thrown,
                        'ip_address' => $ipAddress,
                        'user_agent' => $userAgent,
                    ]
                )
            );
    }
}
