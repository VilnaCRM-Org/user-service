<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\ConfirmationTokenInterface;
use App\User\Domain\Factory\ConfirmationTokenFactory;

final class ConfirmationTokenFactoryTest extends UnitTestCase
{
    public function testCreate(): void
    {
        $tokenLength = $this->faker->numberBetween(1, 10);
        $factory = new ConfirmationTokenFactory($tokenLength);

        $userID = $this->faker->uuid();
        $confirmationToken = $factory->create($userID);

        $this->assertInstanceOf(
            ConfirmationTokenInterface::class,
            $confirmationToken
        );
    }

    public function testCreateKeepsOnlyTheDigestAsTokenValue(): void
    {
        $factory = new ConfirmationTokenFactory(8);

        $token = $factory->create($this->faker->uuid());

        $this->assertMatchesRegularExpression(
            '/^[0-9a-f]{16}$/',
            (string) $token->getPlainToken()
        );
        $this->assertSame(
            hash('sha256', (string) $token->getPlainToken()),
            $token->getTokenValue()
        );
    }

    public function testCreateFromPlainTokenUsesSha256(): void
    {
        $factory = new ConfirmationTokenFactory(8);
        $userID = $this->faker->uuid();

        $token = $factory->createFromPlainToken('abc', $userID);

        $this->assertSame('abc', $token->getPlainToken());
        $this->assertSame(
            'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
            $token->getTokenValue()
        );
        $this->assertSame($userID, $token->getUserID());
    }

    public function testCreateIssuesDifferentTokens(): void
    {
        $factory = new ConfirmationTokenFactory(8);
        $userID = $this->faker->uuid();

        $this->assertNotSame(
            $factory->create($userID)->getPlainToken(),
            $factory->create($userID)->getPlainToken()
        );
    }

    public function testRotateIssuesNewTokenForTheSameUser(): void
    {
        $factory = new ConfirmationTokenFactory(8);
        $previous = $factory->create($this->faker->uuid());

        $rotated = $factory->rotate($previous);

        $this->assertSame($previous->getUserID(), $rotated->getUserID());
        $this->assertNotSame($previous->getPlainToken(), $rotated->getPlainToken());
        $this->assertNotSame($previous->getTokenValue(), $rotated->getTokenValue());
        $this->assertSame(
            hash('sha256', (string) $rotated->getPlainToken()),
            $rotated->getTokenValue()
        );
    }

    public function testRotateCarriesOverTheThrottlingState(): void
    {
        $factory = new ConfirmationTokenFactory(8);
        $previous = $factory->create($this->faker->uuid());
        $previous->send();
        $previous->send(new \DateTimeImmutable('+2 minutes'));

        $rotated = $factory->rotate($previous);

        $this->assertSame(2, $rotated->getTimesSent());
        $this->assertEquals(
            $previous->getAllowedToSendAfter(),
            $rotated->getAllowedToSendAfter()
        );
    }
}
