<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Factory\Event;

use App\Shared\Infrastructure\Factory\UuidFactory;
use App\Shared\Infrastructure\Transformer\UuidTransformer;
use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Event\ConfirmationEmailSentEvent;
use App\User\Domain\Factory\ConfirmationTokenFactory;
use App\User\Domain\Factory\ConfirmationTokenFactoryInterface;
use App\User\Domain\Factory\Event\ConfirmationEmailSendEventFactory;
use App\User\Domain\Factory\Event\ConfirmationEmailSendEventFactoryInterface;
use App\User\Domain\Factory\UserFactory;
use App\User\Domain\Factory\UserFactoryInterface;

final class ConfirmationEmailSendEventFactoryTest extends UnitTestCase
{
    private ConfirmationEmailSendEventFactoryInterface $factory;
    private UserFactoryInterface $userFactory;
    private UuidTransformer $transformer;
    private ConfirmationTokenFactoryInterface $confirmationTokenFactory;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->factory = new ConfirmationEmailSendEventFactory();
        $this->userFactory = new UserFactory();
        $this->transformer = new UuidTransformer(new UuidFactory());
        $this->confirmationTokenFactory = new ConfirmationTokenFactory(
            $this->faker->numberBetween(1, 10)
        );
    }

    public function testCreateEventRequiresPlainToken(): void
    {
        $userId = $this->faker->uuid();
        $user = $this->userFactory->create(
            $this->faker->email(),
            $this->faker->name(),
            $this->faker->password(),
            $this->transformer->transformFromString($userId)
        );
        $storedToken = new ConfirmationToken(
            hash('sha256', $this->faker->uuid()),
            $userId
        );

        $this->expectException(\LogicException::class);

        $this->factory->create($storedToken, $user, $this->faker->uuid());
    }

    public function testCreateEvent(): void
    {
        $email = $this->faker->email();
        $initials = $this->faker->name();
        $password = $this->faker->password();
        $userId = $this->faker->uuid();

        $user = $this->userFactory->create(
            $email,
            $initials,
            $password,
            $this->transformer->transformFromString($userId)
        );
        $token = $this->confirmationTokenFactory->create($userId);
        $eventId = $this->faker->uuid();

        $event = $this->factory->create($token, $user, $eventId);

        $this->assertInstanceOf(
            ConfirmationEmailSentEvent::class,
            $event
        );
        $this->assertSame($token->getPlainToken(), $event->tokenValue);
        $this->assertNotSame($token->getTokenValue(), $event->tokenValue);
        $this->assertEquals($user->getEmail(), $event->emailAddress);
    }
}
