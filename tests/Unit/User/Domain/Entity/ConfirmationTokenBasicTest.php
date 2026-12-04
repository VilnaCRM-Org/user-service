<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Exception\UserTimedOutException;
use App\User\Domain\Factory\ConfirmationTokenFactory;
use App\User\Domain\Factory\ConfirmationTokenFactoryInterface;

final class ConfirmationTokenBasicTest extends UnitTestCase
{
    private ConfirmationToken $confirmationToken;
    private ConfirmationTokenFactoryInterface $confirmationTokenFactory;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->confirmationTokenFactory = new ConfirmationTokenFactory(
            $this->faker->numberBetween(1, 10)
        );
        $this->confirmationToken =
            $this->confirmationTokenFactory->create($this->faker->uuid());
    }

    public function testReconstitutedTokenHasNoPlainToken(): void
    {
        $digest = hash('sha256', $this->faker->uuid());

        $token = new ConfirmationToken($digest, $this->faker->uuid());

        $this->assertNull($token->getPlainToken());
        $this->assertSame($digest, $token->getTokenValue());
    }

    public function testTokenKeepsTheTransientPlainTokenItWasGiven(): void
    {
        $plain = $this->faker->uuid();

        $token = new ConfirmationToken(hash('sha256', $plain), 'user', $plain);

        $this->assertSame($plain, $token->getPlainToken());
        $this->assertSame(hash('sha256', $plain), $token->getTokenValue());
    }

    public function testSend(): void
    {
        $this->confirmationToken->send();
        $this->expectException(UserTimedOutException::class);
        $this->confirmationToken->send();
    }

    public function testSendWithDatetime(): void
    {
        $this->expectException(UserTimedOutException::class);
        $this->confirmationToken->send(
            $this->confirmationToken->getAllowedToSendAfter()
        );
    }

    public function testSetTimesSend(): void
    {
        $num = $this->faker->numberBetween(1, 10);
        $this->confirmationToken->setTimesSent($num);

        $this->assertEquals($num, $this->confirmationToken->getTimesSent());
    }

    public function testSetTokenValue(): void
    {
        $value = $this->faker->uuid();
        $this->confirmationToken->setTokenValue($value);

        $this->assertEquals($value, $this->confirmationToken->getTokenValue());
    }

    public function testSetUserId(): void
    {
        $userId = $this->faker->uuid();
        $this->confirmationToken->setUserID($userId);

        $this->assertEquals($userId, $this->confirmationToken->getUserID());
    }

    public function testSendIncrementsTimesSent(): void
    {
        $this->assertEquals(0, $this->confirmationToken->getTimesSent());
        $this->confirmationToken->send();
        $this->assertEquals(1, $this->confirmationToken->getTimesSent());
    }

    public function testSetAllowedToSendAfter(): void
    {
        $allowedToSendAfter = new \DateTimeImmutable();
        $this->confirmationToken->setAllowedToSendAfter($allowedToSendAfter);

        $this->assertEquals(
            $allowedToSendAfter,
            $this->confirmationToken->getAllowedToSendAfter()
        );
    }
}
