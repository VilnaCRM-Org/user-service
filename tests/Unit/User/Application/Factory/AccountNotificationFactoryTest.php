<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Application\Factory;

use App\Shared\Application\DTO\BusEnvelope;
use App\Shared\Domain\Bus\Event\DomainEvent;
use App\Tests\Shared\Bus\Support\BusEnvelopeEncoderFixture;
use App\Tests\Unit\UnitTestCase;
use App\Tests\Unit\User\Application\Factory\Stub\AccountNotificationFactoryFixture;
use App\User\Application\Factory\AccountNotificationFactory;
use App\User\Domain\Event\AllSessionsRevokedEvent;
use App\User\Domain\Event\EmailChangedEvent;
use App\User\Domain\Event\PasswordChangedEvent;
use App\User\Domain\Event\PasswordResetConfirmedEvent;
use App\User\Domain\Event\SessionRevokedEvent;
use App\User\Domain\Event\TwoFactorDisabledEvent;
use App\User\Domain\Event\TwoFactorEnabledEvent;
use App\User\Domain\Event\UserUpdatedEvent;

final class AccountNotificationFactoryTest extends UnitTestCase
{
    private const USER_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e55';
    private const EVENT_ID = '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e44';
    private const OCCURRED_ON = '2026-11-28T12:15:30+02:00';
    private const EMAIL = 'owner.secret@example.com';
    private const OLD_EMAIL = 'previous.secret@example.com';

    private AccountNotificationFactory $factory;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->factory = AccountNotificationFactoryFixture::create();
    }

    public function testPasswordChange(): void
    {
        $envelope = $this->created(new PasswordChangedEvent(
            self::USER_ID,
            self::EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.password_changed', $envelope->type());
        self::assertSame(['code' => 'password_changed'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testAPasswordChangeWithoutAnOwnerProducesNothing(): void
    {
        $event = PasswordChangedEvent::fromPrimitives(
            ['email' => self::EMAIL],
            self::EVENT_ID,
            self::OCCURRED_ON
        );

        self::assertNull($this->factory->create($event));
    }

    public function testPasswordReset(): void
    {
        $envelope = $this->created(new PasswordResetConfirmedEvent(
            self::USER_ID,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.password_reset', $envelope->type());
        self::assertSame(['code' => 'password_reset'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testEmailChange(): void
    {
        $envelope = $this->created(new EmailChangedEvent(
            self::USER_ID,
            self::EMAIL,
            self::OLD_EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.email_changed', $envelope->type());
        self::assertSame(['code' => 'email_changed'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testNameChange(): void
    {
        $envelope = $this->created($this->userUpdated(true));

        self::assertSame('user.account.name_changed', $envelope->type());
        self::assertSame(['code' => 'name_changed'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testAnUpdateThatKeepsTheNameProducesNothing(): void
    {
        self::assertNull($this->factory->create($this->userUpdated(false)));
    }

    public function testTwoFactorEnabled(): void
    {
        $envelope = $this->created(new TwoFactorEnabledEvent(
            self::USER_ID,
            self::EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.two_factor_enabled', $envelope->type());
        self::assertSame(['code' => 'two_factor_enabled'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testTwoFactorDisabled(): void
    {
        $envelope = $this->created(new TwoFactorDisabledEvent(
            self::USER_ID,
            self::EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.two_factor_disabled', $envelope->type());
        self::assertSame(['code' => 'two_factor_disabled'], $envelope->data());
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testAllSessionsRevokedCarriesItsParameters(): void
    {
        $envelope = $this->created(new AllSessionsRevokedEvent(
            self::USER_ID,
            'user_initiated',
            3,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.all_sessions_revoked', $envelope->type());
        self::assertSame(
            [
                'code' => 'all_sessions_revoked',
                'params' => ['reason' => 'user_initiated', 'revokedCount' => 3],
            ],
            $envelope->data()
        );
        self::assertSame(self::USER_ID, $envelope->userId());
    }

    public function testNoSessionsRevokedProducesNothing(): void
    {
        $event = new AllSessionsRevokedEvent(
            self::USER_ID,
            'user_initiated',
            0,
            self::EVENT_ID,
            self::OCCURRED_ON
        );

        self::assertNull($this->factory->create($event));
    }

    public function testARevocationCausedByAPasswordChangeProducesNothing(): void
    {
        $event = new AllSessionsRevokedEvent(
            self::USER_ID,
            'password_change',
            3,
            self::EVENT_ID,
            self::OCCURRED_ON
        );

        self::assertNull($this->factory->create($event));
    }

    public function testARevocationCausedByAPasswordResetIsStillReported(): void
    {
        $envelope = $this->created(new AllSessionsRevokedEvent(
            self::USER_ID,
            'password_reset',
            1,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('user.account.all_sessions_revoked', $envelope->type());
    }

    public function testEventsOutsideTheTableProduceNothing(): void
    {
        $event = new SessionRevokedEvent(
            self::USER_ID,
            $this->faker->uuid(),
            'sign_out',
            self::EVENT_ID
        );

        self::assertNull($this->factory->create($event));
    }

    public function testTheOccurrenceTimeIsConvertedToUtc(): void
    {
        $envelope = $this->created(new PasswordChangedEvent(
            self::USER_ID,
            self::EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertSame('2026-11-28T10:15:30Z', $envelope->occurredAt());
    }

    public function testNoEnvelopeEverCarriesAnEmailAddressOrAName(): void
    {
        foreach ($this->eventsCarryingAnEmailAddress() as $event) {
            $json = BusEnvelopeEncoderFixture::encode($this->created($event));

            self::assertStringNotContainsString('secret', $json);
            self::assertStringNotContainsString('@', $json);
        }
    }

    public function testTheEnvelopeIdIsStableForTheSameDomainEvent(): void
    {
        $first = $this->created($this->userUpdated(true));
        $replay = $this->created($this->userUpdated(true));

        self::assertSame($first->id(), $replay->id());
    }

    public function testTheEnvelopeIdIsALowercaseVersionFiveUuid(): void
    {
        $envelope = $this->created($this->userUpdated(true));

        self::assertMatchesRegularExpression(
            '/^[0-9a-f]{8}-[0-9a-f]{4}-5[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/',
            $envelope->id()
        );
    }

    public function testTheEnvelopeIdNeverChangesForAGivenDomainEvent(): void
    {
        $envelope = $this->created($this->userUpdated(true));

        self::assertSame('dfb73444-a392-5f66-8d27-28fd5572e975', $envelope->id());
    }

    public function testDomainEventsOfOneCommandGetDistinctEnvelopeIds(): void
    {
        $password = $this->created(new PasswordChangedEvent(
            self::USER_ID,
            self::EMAIL,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));
        $sessions = $this->created(new AllSessionsRevokedEvent(
            self::USER_ID,
            'user_initiated',
            1,
            self::EVENT_ID,
            self::OCCURRED_ON
        ));

        self::assertNotSame($password->id(), $sessions->id());
    }

    public function testDifferentDomainEventsGetDifferentEnvelopeIds(): void
    {
        $first = $this->created($this->userUpdated(true));
        $second = $this->created(new UserUpdatedEvent(
            self::USER_ID,
            self::EMAIL,
            null,
            true,
            '0195a5c2-7d52-7a11-9c3e-5b6d1f0a2e99',
            self::OCCURRED_ON
        ));

        self::assertNotSame($first->id(), $second->id());
    }

    /**
     * @return list<DomainEvent>
     */
    private function eventsCarryingAnEmailAddress(): array
    {
        $args = [self::USER_ID, self::EMAIL];
        $at = [self::EVENT_ID, self::OCCURRED_ON];

        return [
            new PasswordChangedEvent(...$args, ...$at),
            new EmailChangedEvent(...$args, ...[self::OLD_EMAIL, ...$at]),
            $this->userUpdated(true),
            new TwoFactorEnabledEvent(...$args, ...$at),
            new TwoFactorDisabledEvent(...$args, ...$at),
        ];
    }

    private function userUpdated(bool $fullNameChanged): UserUpdatedEvent
    {
        return new UserUpdatedEvent(
            self::USER_ID,
            self::EMAIL,
            self::OLD_EMAIL,
            $fullNameChanged,
            self::EVENT_ID,
            self::OCCURRED_ON
        );
    }

    private function created(DomainEvent $event): BusEnvelope
    {
        $envelope = $this->factory->create($event);
        self::assertNotNull($envelope);

        return $envelope;
    }
}
