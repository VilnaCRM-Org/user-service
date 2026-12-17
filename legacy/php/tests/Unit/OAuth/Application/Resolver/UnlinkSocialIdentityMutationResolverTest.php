<?php

declare(strict_types=1);

namespace App\Tests\Unit\OAuth\Application\Resolver;

use App\OAuth\Application\Command\UnlinkSocialIdentityCommand;
use App\OAuth\Application\Resolver\UnlinkSocialIdentityMutationResolver;
use App\OAuth\Domain\Exception\LastSignInMethodException;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Tests\Unit\User\Application\Resolver\AuthMutationResolverTestCase;
use PHPUnit\Framework\MockObject\MockObject;

final class UnlinkSocialIdentityMutationResolverTest extends AuthMutationResolverTestCase
{
    private CommandBusInterface&MockObject $commandBus;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->commandBus = $this->createMock(CommandBusInterface::class);
    }

    public function testDispatchesUnlinkForTheAuthenticatedUserAndReturnsSuccess(): void
    {
        $userId = $this->faker->uuid();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->equalTo(
                new UnlinkSocialIdentityCommand('github', $userId, 'session-id')
            ));

        $payload = $this->createResolver($userId)->__invoke(
            null,
            ['args' => ['input' => ['provider' => 'github']]]
        );

        $this->assertTrue($payload->isSuccess());
        $this->assertSame('auth-success', $payload->getId());
    }

    public function testPassesTheTwoFactorCodeToTheCommand(): void
    {
        $userId = $this->faker->uuid();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->equalTo(
                new UnlinkSocialIdentityCommand('github', $userId, 'session-id', '123456')
            ));

        $this->createResolver($userId)->__invoke(
            null,
            ['args' => ['input' => ['provider' => 'github', 'twoFactorCode' => '123456']]]
        );
    }

    public function testNonStringTwoFactorCodeIsIgnored(): void
    {
        $userId = $this->faker->uuid();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->equalTo(
                new UnlinkSocialIdentityCommand('github', $userId, 'session-id')
            ));

        $this->createResolver($userId)->__invoke(
            null,
            ['args' => ['input' => ['provider' => 'github', 'twoFactorCode' => 123456]]]
        );
    }

    public function testMissingProviderArgumentBecomesAnEmptyProvider(): void
    {
        $userId = $this->faker->uuid();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->equalTo(
                new UnlinkSocialIdentityCommand('', $userId, 'session-id')
            ));

        $this->createResolver($userId)->__invoke(null, []);
    }

    public function testNonStringProviderArgumentBecomesAnEmptyProvider(): void
    {
        $userId = $this->faker->uuid();
        $this->commandBus->expects($this->once())
            ->method('dispatch')
            ->with($this->equalTo(
                new UnlinkSocialIdentityCommand('', $userId, 'session-id')
            ));

        $this->createResolver($userId)->__invoke(
            null,
            ['args' => ['input' => ['provider' => ['github']]]]
        );
    }

    public function testRefusalsPropagateToTheClient(): void
    {
        $this->commandBus->method('dispatch')
            ->willThrowException(new LastSignInMethodException());

        $this->expectException(LastSignInMethodException::class);

        $this->createResolver($this->faker->uuid())->__invoke(
            null,
            ['args' => ['input' => ['provider' => 'github']]]
        );
    }

    private function createResolver(string $userId): UnlinkSocialIdentityMutationResolver
    {
        return new UnlinkSocialIdentityMutationResolver(
            $this->commandBus,
            $this->authPayloadFactory(),
            $this->currentUserIdentityResolver(
                $this->faker->safeEmail(),
                'session-id',
                $userId
            ),
        );
    }
}
