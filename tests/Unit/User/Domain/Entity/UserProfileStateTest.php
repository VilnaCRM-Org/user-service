<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\User\Domain\Entity\User;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Exception\PasswordAlreadySetException;

final class UserProfileStateTest extends UserTestCase
{
    private User $subject;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->subject = $this->createUser('profile.state@example.com');
    }

    public function testNewUserHasAKnownPasswordAndNoPendingEmail(): void
    {
        $this->assertTrue($this->subject->hasPassword());
        $this->assertTrue($this->subject->getHasPassword());
        $this->assertNull($this->subject->getPendingEmail());
    }

    public function testMarkPasswordAsUnknown(): void
    {
        $this->subject->markPasswordAsUnknown();

        $this->assertFalse($this->subject->hasPassword());
        $this->assertFalse($this->subject->getHasPassword());
    }

    public function testSetPasswordMakesThePasswordKnown(): void
    {
        $this->subject->markPasswordAsUnknown();

        $this->subject->setPassword($this->faker->sha256());

        $this->assertTrue($this->subject->hasPassword());
    }

    public function testHydrationSettersForHasPasswordAndPendingEmail(): void
    {
        $this->subject->setHasPassword(false);
        $this->subject->setPendingEmail('pending@example.org');

        $this->assertFalse($this->subject->hasPassword());
        $this->assertSame('pending@example.org', $this->subject->getPendingEmail());
    }

    public function testIsEmailChangeIgnoresCaseAndWhitespace(): void
    {
        $user = $this->createUser('Own.User@Example.com');

        $this->assertFalse($user->isEmailChange('  OWN.user@example.COM '));
        $this->assertTrue($user->isEmailChange('other@example.com'));
    }

    public function testIsEmailChangeIgnoresAMissingStoredNormalizedEmail(): void
    {
        $user = $this->createUser('Legacy.User@Example.com');
        $normalizedEmail = new \ReflectionProperty(User::class, 'normalizedEmail');
        $normalizedEmail->setValue($user, '');

        $this->assertFalse($user->isEmailChange('legacy.user@example.com'));
        $this->assertTrue($user->isEmailChange('other@example.com'));
    }

    public function testSetInitialPasswordStoresTheHashAndEmitsPasswordChanged(): void
    {
        $eventID = $this->faker->uuid();
        $hash = $this->faker->sha256();
        $this->subject->markPasswordAsUnknown();
        $event = $this->stubPasswordChanged($eventID);

        $events = $this->subject->setInitialPassword(
            $hash,
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->assertSame($hash, $this->subject->getPassword());
        $this->assertTrue($this->subject->hasPassword());
        $this->assertSame([$event], $events->toArray());
    }

    public function testSetInitialPasswordIsRejectedWhenAPasswordIsAlreadyKnown(): void
    {
        $originalHash = $this->subject->getPassword();
        $this->userUpdateEventFactory->expects($this->never())->method('createPasswordChanged');

        try {
            $this->subject->setInitialPassword(
                $this->faker->sha256(),
                $this->faker->uuid(),
                $this->userUpdateEventFactory
            );
            $this->fail('Expected PasswordAlreadySetException.');
        } catch (PasswordAlreadySetException) {
            $this->assertSame($originalHash, $this->subject->getPassword());
        }
    }

    public function testCompleteEmailChangeSwitchesAndConfirmsTheAddress(): void
    {
        $user = $this->createUser('old@example.com');
        $user->setConfirmed(false);
        $user->setPendingEmail('New.Address@Example.com');
        $eventID = $this->faker->uuid();
        $expected = $this->expectEmailChanged($user, $eventID);

        $event = $user->completeEmailChange(
            'New.Address@Example.com',
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->assertSame($expected, $event);
        $this->assertSame('New.Address@Example.com', $user->getEmail());
        $this->assertSame('new.address@example.com', $user->getNormalizedEmail());
        $this->assertTrue($user->isConfirmed());
        $this->assertNull($user->getPendingEmail());
    }

    public function testCancelEmailChangeClearsThePendingAddressOnly(): void
    {
        $user = $this->createUser('old@example.com');
        $user->setPendingEmail('new@example.com');

        $user->cancelEmailChange();

        $this->assertNull($user->getPendingEmail());
        $this->assertSame('old@example.com', $user->getEmail());
        $this->assertTrue($user->isConfirmed());
    }

    private function expectEmailChanged(User $user, string $eventID): EmailChangedEvent
    {
        $expected = new EmailChangedEvent(
            (string) $user->getId(),
            'New.Address@Example.com',
            'old@example.com',
            $eventID
        );
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createEmailChanged')
            ->with($user, 'old@example.com', $eventID)
            ->willReturn($expected);

        return $expected;
    }

    private function createUser(string $email): User
    {
        $user = $this->userFactory->create(
            $email,
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );
        $user->setConfirmed(true);

        return $user;
    }

    private function stubPasswordChanged(string $eventID): PasswordChangedEvent
    {
        $event = new PasswordChangedEvent($this->subject->getEmail(), $eventID);
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createPasswordChanged')
            ->with($this->subject->getEmail(), $eventID)
            ->willReturn($event);

        return $event;
    }
}
