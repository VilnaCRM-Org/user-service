<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Domain\Entity;

use App\Shared\Domain\Collection\DomainEventCollection;
use App\User\Domain\Entity\User;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\EmailChangeRequestedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\UserConfirmedEvent;
use App\User\Domain\Exception\PasswordAlreadySetException;
use App\User\Domain\ValueObject\UserUpdate;

final class UserTest extends UserTestCase
{
    public function testNewUserIsNotConfirmedByDefault(): void
    {
        $user = $this->userFactory->create(
            $this->faker->email(),
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );

        $this->assertUserNotConfirmed($user);
        $this->assertConfirmedPropertyIsFalse($user);
    }

    public function testDirectConstructionStartsUnconfirmed(): void
    {
        $user = new User(
            $this->faker->email(),
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );

        $this->assertFalse($user->isConfirmed());
    }

    public function testConfirm(): void
    {
        $token =
            $this->confirmationTokenFactory->create($this->faker->uuid());
        $eventID = $this->faker->uuid();

        $this->userConfirmedEventFactory->expects($this->once())
            ->method('create')
            ->with($token, $eventID)
            ->willReturn(new UserConfirmedEvent($token->getTokenValue(), $eventID));

        $confirmedEvent = $this->user->confirm(
            $token,
            $eventID,
            $this->userConfirmedEventFactory
        );

        $this->assertInstanceOf(
            UserConfirmedEvent::class,
            $confirmedEvent
        );
        $this->assertTrue($this->user->isConfirmed());
    }

    public function testUpdate(): void
    {
        $oldEmail = $this->user->getEmail();
        $updateData = $this->createUpdateData();
        $hashedNewPassword = $this->faker->password();
        $eventID = $this->faker->uuid();

        $expectedEvent = $this->setupEmailChangeRequestedFactoryMock($updateData->newEmail, $eventID);

        $events = $this->user->update(
            $updateData,
            $hashedNewPassword,
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->makeUpdateAssertions($events, $updateData, $hashedNewPassword, $expectedEvent);
        $this->assertSame($oldEmail, $this->user->getEmail());
    }

    public function testUpdateEmitsPasswordChangedEventWhenPasswordDiffers(): void
    {
        $eventID = $this->faker->uuid();
        $updateData = $this->createPasswordChangeUpdate();

        $expectedEvent = $this->stubPasswordChangedFactory($eventID);

        $events = $this->user->update(
            $updateData,
            $this->faker->sha256(),
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->assertContains($expectedEvent, $events->toArray());
    }

    public function testUpdateDoesNotEmitPasswordChangedEventWhenPasswordIsSame(): void
    {
        $samePassword = $this->faker->password();
        $eventID = $this->faker->uuid();

        $updateData = new UserUpdate(
            $this->user->getEmail(),
            $this->faker->name(),
            $samePassword,
            $samePassword,
        );

        $this->userUpdateEventFactory->expects($this->never())
            ->method('createPasswordChanged');

        $events = $this->user->update(
            $updateData,
            null,
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->assertTrue($events->isEmpty());
    }

    public function testSetId(): void
    {
        $id = $this->faker->uuid();
        $this->user->setId($this->uuidTransformer->transformFromString($id));

        $this->assertEquals($id, $this->user->getId());
    }

    public function testSetEmail(): void
    {
        $email = $this->faker->email();
        $this->user->setEmail($email);

        $this->assertEquals($email, $this->user->getEmail());
    }

    public function testConstructorNormalizesEmail(): void
    {
        $user = new User(
            '  Mixed.Case@Example.COM ',
            $this->faker->name(),
            $this->faker->password(),
            $this->uuidTransformer->transformFromString($this->faker->uuid())
        );

        $this->assertSame('mixed.case@example.com', $user->getNormalizedEmail());
    }

    public function testSetEmailKeepsNormalizedEmailInSync(): void
    {
        $this->user->setEmail('  New.Address@Example.COM ');

        $this->assertSame('  New.Address@Example.COM ', $this->user->getEmail());
        $this->assertSame(
            'new.address@example.com',
            $this->user->getNormalizedEmail()
        );
    }

    public function testRequestedEmailChangeKeepsCurrentNormalizedEmail(): void
    {
        $eventID = $this->faker->uuid();
        $newEmail = '  Updated.User@Example.ORG ';
        $updateData = new UserUpdate(
            $newEmail,
            $this->faker->name(),
            $this->faker->password(),
            $this->faker->password(),
        );
        $this->userUpdateEventFactory->method('createEmailChangeRequested')
            ->willReturn(new EmailChangeRequestedEvent(
                (string) $this->user->getId(),
                $this->user->getEmail(),
                $newEmail,
                $eventID
            ));
        $currentNormalized = $this->user->getNormalizedEmail();

        $this->user->update(
            $updateData,
            $this->faker->sha256(),
            $eventID,
            $this->userUpdateEventFactory
        );

        $this->assertSame($currentNormalized, $this->user->getNormalizedEmail());
        $this->assertSame($newEmail, $this->user->getPendingEmail());
    }

    public function testNewUserHasAKnownPasswordAndNoPendingEmail(): void
    {
        $this->assertTrue($this->user->hasPassword());
        $this->assertTrue($this->user->getHasPassword());
        $this->assertNull($this->user->getPendingEmail());
    }

    public function testMarkPasswordAsUnknown(): void
    {
        $this->user->markPasswordAsUnknown();

        $this->assertFalse($this->user->hasPassword());
        $this->assertFalse($this->user->getHasPassword());
    }

    public function testSetPasswordMakesThePasswordKnown(): void
    {
        $this->user->markPasswordAsUnknown();

        $this->user->setPassword($this->faker->sha256());

        $this->assertTrue($this->user->hasPassword());
    }

    public function testHydrationSettersForHasPasswordAndPendingEmail(): void
    {
        $this->user->setHasPassword(false);
        $this->user->setPendingEmail('pending@example.org');

        $this->assertFalse($this->user->hasPassword());
        $this->assertSame('pending@example.org', $this->user->getPendingEmail());
    }

    public function testIsEmailChangeIgnoresCaseAndWhitespace(): void
    {
        $user = $this->createConfirmedUser('Own.User@Example.com');

        $this->assertFalse($user->isEmailChange('  OWN.user@example.COM '));
        $this->assertTrue($user->isEmailChange('other@example.com'));
    }

    public function testSetInitialPasswordStoresTheHashAndEmitsPasswordChanged(): void
    {
        $eventID = $this->faker->uuid();
        $hash = $this->faker->sha256();
        $this->user->markPasswordAsUnknown();
        $event = $this->stubPasswordChangedFactory($eventID);

        $events = $this->user->setInitialPassword($hash, $eventID, $this->userUpdateEventFactory);

        $this->assertSame($hash, $this->user->getPassword());
        $this->assertTrue($this->user->hasPassword());
        $this->assertSame([$event], $events->toArray());
    }

    public function testSetInitialPasswordIsRejectedWhenAPasswordIsAlreadyKnown(): void
    {
        $originalHash = $this->user->getPassword();
        $this->userUpdateEventFactory->expects($this->never())->method('createPasswordChanged');

        try {
            $this->user->setInitialPassword(
                $this->faker->sha256(),
                $this->faker->uuid(),
                $this->userUpdateEventFactory
            );
            $this->fail('Expected PasswordAlreadySetException.');
        } catch (PasswordAlreadySetException) {
            $this->assertSame($originalHash, $this->user->getPassword());
        }
    }

    public function testCompleteEmailChangeSwitchesAndConfirmsTheAddress(): void
    {
        $user = $this->createConfirmedUser('old@example.com');
        $user->setConfirmed(false);
        $user->setPendingEmail('New.Address@Example.com');
        $eventID = $this->faker->uuid();
        $expected = new EmailChangedEvent((string) $user->getId(), 'New.Address@Example.com', 'old@example.com', $eventID);
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createEmailChanged')
            ->with($user, 'old@example.com', $eventID)
            ->willReturn($expected);

        $event = $user->completeEmailChange('New.Address@Example.com', $eventID, $this->userUpdateEventFactory);

        $this->assertSame($expected, $event);
        $this->assertSame('New.Address@Example.com', $user->getEmail());
        $this->assertSame('new.address@example.com', $user->getNormalizedEmail());
        $this->assertTrue($user->isConfirmed());
        $this->assertNull($user->getPendingEmail());
    }

    public function testCancelEmailChangeClearsThePendingAddressOnly(): void
    {
        $user = $this->createConfirmedUser('old@example.com');
        $user->setPendingEmail('new@example.com');

        $user->cancelEmailChange();

        $this->assertNull($user->getPendingEmail());
        $this->assertSame('old@example.com', $user->getEmail());
        $this->assertTrue($user->isConfirmed());
    }

    public function testSetNormalizedEmailOverridesStoredValue(): void
    {
        $this->user->setNormalizedEmail('hydrated@example.com');

        $this->assertSame(
            'hydrated@example.com',
            $this->user->getNormalizedEmail()
        );
    }

    public function testSetInitials(): void
    {
        $initials = $this->faker->name();
        $this->user->setInitials($initials);

        $this->assertEquals($initials, $this->user->getInitials());
    }

    public function testSetConfirmed(): void
    {
        $confirmed = true;
        $this->user->setConfirmed(true);

        $this->assertEquals($confirmed, $this->user->isConfirmed());
    }

    public function testUpgradePasswordHash(): void
    {
        $newHash = $this->faker->sha256();

        $this->user->upgradePasswordHash($newHash);

        $this->assertSame($newHash, $this->user->getPassword());
    }

    public function testSetPassword(): void
    {
        $newPassword = $this->faker->password();

        $this->user->setPassword($newPassword);

        $this->assertSame($newPassword, $this->user->getPassword());
    }

    private function createConfirmedUser(string $email): User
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

    private function updateEmail(User $user, string $email): DomainEventCollection
    {
        $password = $this->faker->password();

        return $user->update(
            new UserUpdate($email, $this->faker->name(), $password, $password),
            $this->faker->sha256(),
            $this->faker->uuid(),
            $this->userUpdateEventFactory
        );
    }

    private function assertUserNotConfirmed(User $user): void
    {
        $this->assertFalse(
            $user->isConfirmed(),
            'New user must not be confirmed'
        );
        $this->assertNotTrue(
            $user->isConfirmed(),
            'Double-check: new user is definitely not confirmed'
        );
    }

    private function assertConfirmedPropertyIsFalse(User $user): void
    {
        $reflection = new \ReflectionClass($user);
        $property = $reflection->getProperty('confirmed');
        $this->assertFalse(
            $property->getValue($user),
            'Confirmed property must be false after construction'
        );
        $this->assertSame(
            false,
            $property->getValue($user),
            'Confirmed must be exactly false (not null or other)'
        );
    }

    private function makeUpdateAssertions(
        DomainEventCollection $events,
        UserUpdate $updateData,
        string $hashedNewPassword,
        EmailChangeRequestedEvent $expectedEmailChangedEvent
    ): void {
        $this->assertInstanceOf(DomainEventCollection::class, $events);
        $this->assertFalse($events->isEmpty());
        $this->assertContains(
            $expectedEmailChangedEvent,
            $events->toArray(),
            'EmailChangeRequestedEvent should be present in the events collection'
        );
        $this->assertEquals($updateData->newEmail, $this->user->getPendingEmail());
        $this->assertEquals(
            $updateData->newInitials,
            $this->user->getInitials()
        );
        $this->assertEquals($hashedNewPassword, $this->user->getPassword());
    }

    private function createPasswordChangeUpdate(): UserUpdate
    {
        return new UserUpdate(
            $this->user->getEmail(),
            $this->faker->name(),
            $this->faker->password(),
            $this->faker->password(),
        );
    }

    private function stubPasswordChangedFactory(
        string $eventID
    ): PasswordChangedEvent {
        $event = new PasswordChangedEvent(
            $this->user->getEmail(),
            $eventID
        );
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createPasswordChanged')
            ->with($this->user->getEmail(), $eventID)
            ->willReturn($event);

        return $event;
    }

    private function createUpdateData(): UserUpdate
    {
        return new UserUpdate(
            $this->faker->email(),
            $this->faker->name(),
            $this->faker->password(),
            $this->faker->password()
        );
    }

    private function setupEmailChangeRequestedFactoryMock(
        string $newEmail,
        string $eventID
    ): EmailChangeRequestedEvent {
        $expectedEvent = new EmailChangeRequestedEvent(
            (string) $this->user->getId(),
            $this->user->getEmail(),
            $newEmail,
            $eventID
        );
        $this->userUpdateEventFactory->expects($this->once())
            ->method('createEmailChangeRequested')
            ->with($this->user, $newEmail, $eventID)
            ->willReturn($expectedEvent);

        return $expectedEvent;
    }
}
